//! The side of the people: signing in with a passkey and managing servers.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use anyhow::anyhow;
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, FromRequestParts, Path, Query, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use webauthn_rs::prelude::{
    DiscoverableAuthentication, PasskeyRegistration, PublicKeyCredential,
    RegisterPublicKeyCredential, Uuid,
};

use crate::nodes::Silent;
use crate::store::{PageId, Role, ServerId, Waiting};
use crate::{Panel, adding, now, secret};

const DAY: u64 = 24 * 60 * 60_000;
const SESSION_LIFETIME: u64 = 90 * DAY;
const INVITATION_LIFETIME: u64 = 7 * DAY;
/// How long somebody may take to confirm on their computer or phone.
const CEREMONY_LIFETIME: Duration = Duration::from_secs(5 * 60);
const MAX_CEREMONIES: usize = 20_000;
/// The pictures of a server and its project in Base64, and the texts.
const MAX_BODY: usize = 320 * 1024;
const MAX_NAME: usize = 32;
/// The name of a cookie.
const SESSION: &str = "session";
/// Pages of other sites cannot send it.
const FROM_PAGE: &str = "x-panel";

enum Ceremony {
    Register {
        state: PasskeyRegistration,
        account: Uuid,
        name: String,
        claim: Claim,
    },
    SignIn(DiscoverableAuthentication),
}

/// What makes somebody the owner of a server.
enum Claim {
    Link(String),
    Page(PageId),
}

/// Those that somebody is about to confirm. The oldest gives way to a new one.
#[derive(Default)]
pub struct Ceremonies(Mutex<VecDeque<(String, Instant, Ceremony)>>);

impl Ceremonies {
    fn add(&self, ceremony: Ceremony) -> String {
        let id = secret::token();
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if open.len() >= MAX_CEREMONIES {
            open.pop_front();
        }
        open.push_back((id.clone(), Instant::now(), ceremony));
        id
    }

    fn take(&self, id: &str) -> Option<Ceremony> {
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        open.retain(|(_, begun, _)| begun.elapsed() < CEREMONY_LIFETIME);
        let at = open.iter().position(|(known, ..)| known == id)?;
        open.remove(at).map(|(.., ceremony)| ceremony)
    }
}

/// The page has a text for each word.
#[derive(Debug)]
pub enum Failure {
    /// Nobody has signed in.
    SignIn,
    /// No such server, or none that this person manages. Which one stays untold.
    NotFound,
    NotAllowed,
    /// The link was used, has expired or never existed.
    Link,
    /// The passkey does not fit.
    Passkey,
    Malformed,
    /// The server cannot be asked now.
    Away,
    /// What the server said about a request.
    Refused(u16, Value),
    Internal(anyhow::Error),
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let (status, word) = match self {
            Self::SignIn => (StatusCode::UNAUTHORIZED, "sign_in"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            Self::NotAllowed => (StatusCode::FORBIDDEN, "not_allowed"),
            Self::Link => (StatusCode::GONE, "link"),
            Self::Passkey => (StatusCode::FORBIDDEN, "passkey"),
            Self::Malformed => (StatusCode::BAD_REQUEST, "malformed"),
            Self::Away => (StatusCode::SERVICE_UNAVAILABLE, "away"),
            Self::Refused(409, _) => (StatusCode::CONFLICT, "outdated"),
            Self::Refused(_, body) => {
                let text = json!({ "error": "refused", "text": body["error"] });
                return (StatusCode::BAD_REQUEST, Json(text)).into_response();
            }
            Self::Internal(error) => {
                eprintln!("a request failed: {error:#}");
                (StatusCode::INTERNAL_SERVER_ERROR, "internal")
            }
        };
        (status, Json(json!({ "error": word }))).into_response()
    }
}

impl From<anyhow::Error> for Failure {
    fn from(error: anyhow::Error) -> Self {
        Self::Internal(error)
    }
}

impl From<JsonRejection> for Failure {
    fn from(_: JsonRejection) -> Self {
        Self::Malformed
    }
}

impl From<Silent> for Failure {
    fn from(_: Silent) -> Self {
        Self::Away
    }
}

type Shared = State<Arc<Panel>>;
type Reply = Result<Json<Value>, Failure>;
type Body<T> = Result<Json<T>, JsonRejection>;

pub fn router() -> Router<Arc<Panel>> {
    let api = Router::new()
        .route("/me", get(me))
        .route("/register/begin", post(begin_register))
        .route("/register/finish", post(finish_register))
        .route("/sign-in/begin", post(begin_sign_in))
        .route("/sign-in/finish", post(finish_sign_in))
        .route("/sign-out", post(sign_out))
        .route("/links/{code}", get(look_at_link).post(follow_link))
        .route("/servers/{server}", get(overview).delete(disconnect))
        .route("/servers/{server}/players", get(players))
        .route("/servers/{server}/bans", get(bans).post(ban))
        .route("/servers/{server}/bans/{player}", delete(lift_ban))
        .route("/servers/{server}/card", get(card).put(change_card))
        .route(
            "/servers/{server}/updates",
            get(updates).put(change_updates),
        )
        .route("/servers/{server}/phrase-saved", post(phrase_saved))
        .route("/servers/{server}/members", get(members).post(invite))
        .route("/servers/{server}/members/{account}", delete(remove_member))
        .merge(adding::pages())
        .layer(middleware::from_fn(only_from_page))
        .layer(DefaultBodyLimit::max(MAX_BODY));
    Router::new().nest("/api", api)
}

async fn only_from_page(request: Request, next: Next) -> Response {
    if request.method() != Method::GET && !request.headers().contains_key(FROM_PAGE) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut answer = next.run(request).await;
    let no_store = header::HeaderValue::from_static("no-store");
    answer.headers_mut().insert(header::CACHE_CONTROL, no_store);
    answer
}

// Signing in

impl Panel {
    /// A browser gives a cookie with this prefix back only to this very domain.
    fn cookie_name(&self, name: &str) -> String {
        let is_encrypted = self.origin.starts_with("https://");
        format!("{}{name}", if is_encrypted { "__Host-" } else { "" })
    }

    pub(crate) fn cookie(
        &self,
        name: &str,
        token: &str,
        lifetime: u64,
    ) -> [(header::HeaderName, String); 1] {
        let name = self.cookie_name(name);
        let secure = if name.starts_with("__") {
            "; Secure"
        } else {
            ""
        };
        let age = lifetime / 1000;
        let cookie =
            format!("{name}={token}; Path=/; Max-Age={age}; HttpOnly; SameSite=Strict{secure}");
        [(header::SET_COOKIE, cookie)]
    }

    pub(crate) fn token<'a>(&self, name: &str, headers: &'a HeaderMap) -> Option<&'a str> {
        let name = self.cookie_name(name);
        let cookies = headers.get(header::COOKIE)?.to_str().ok()?;
        let mut cookies = cookies
            .split(';')
            .filter_map(|pair| pair.trim().split_once('='));
        cookies
            .find(|(known, _)| *known == name)
            .map(|(_, token)| token)
    }

    fn begin_session(&self, account: Uuid) -> anyhow::Result<[(header::HeaderName, String); 1]> {
        let token = secret::token();
        self.store()
            .add_session(&token, account, now() + SESSION_LIFETIME)?;
        Ok(self.cookie(SESSION, &token, SESSION_LIFETIME))
    }
}

/// Whoever has signed in.
pub(crate) struct Person(pub Uuid);

impl FromRequestParts<Arc<Panel>> for Person {
    type Rejection = Failure;

    async fn from_request_parts(parts: &mut Parts, panel: &Arc<Panel>) -> Result<Self, Failure> {
        let token = panel
            .token(SESSION, &parts.headers)
            .ok_or(Failure::SignIn)?;
        let account = panel.store().session(token, now())?;
        Ok(Self(account.ok_or(Failure::SignIn)?))
    }
}

#[derive(Deserialize)]
struct NewAccount {
    /// Not there on the page for new servers.
    code: Option<String>,
    #[serde(default)]
    name: String,
}

/// Only a link or a page with a server makes an account, so there are none
/// without a server.
async fn begin_register(State(panel): Shared, headers: HeaderMap, body: Body<NewAccount>) -> Reply {
    let Json(NewAccount { code, name }) = body?;
    let name: String = name.chars().filter(|letter| !letter.is_control()).collect();
    let name = name.trim().to_owned();
    if name.chars().count() > MAX_NAME {
        return Err(Failure::Malformed);
    }
    let (server, claim) = match code {
        Some(code) => {
            let (server, _) = panel.store().link(&code, now())?.ok_or(Failure::Link)?;
            (server, Claim::Link(code))
        }
        None => {
            let (id, page) = panel.page(&headers)?;
            let server = page.servers.first().ok_or(Failure::Link)?;
            (*server, Claim::Page(id))
        }
    };
    let shown = match name.as_str() {
        "" => panel.name_of(&server).await,
        name => name.to_owned(),
    };
    let account = Uuid::from_bytes(secret::random());
    let begun = panel
        .webauthn
        .start_passkey_registration(account, &shown, &shown, None);
    let (options, state) = begun.map_err(|error| anyhow!(error))?;
    let mut options = serde_json::to_value(options).map_err(|error| anyhow!(error))?;
    // The device has to remember the account, because nobody types a name here.
    let selection = &mut options["publicKey"]["authenticatorSelection"];
    selection["residentKey"] = "required".into();
    selection["requireResidentKey"] = true.into();
    let id = panel.ceremonies.add(Ceremony::Register {
        state,
        account,
        name,
        claim,
    });
    Ok(Json(json!({ "id": id, "options": options["publicKey"] })))
}

#[derive(Deserialize)]
struct Confirmed<T> {
    id: String,
    credential: T,
}

async fn finish_register(
    State(panel): Shared,
    body: Body<Confirmed<RegisterPublicKeyCredential>>,
) -> Result<impl IntoResponse, Failure> {
    let Json(Confirmed { id, credential }) = body?;
    let Some(Ceremony::Register {
        state,
        account,
        name,
        claim,
    }) = panel.ceremonies.take(&id)
    else {
        return Err(Failure::Passkey);
    };
    let finished = panel
        .webauthn
        .finish_passkey_registration(&credential, &state);
    let passkey = finished.map_err(|_| Failure::Passkey)?;
    let server = {
        let store = panel.store();
        // Somebody else may have been quicker.
        match claim {
            Claim::Link(code) => {
                store.link(&code, now())?.ok_or(Failure::Link)?;
                store.add_account(account, &name, &passkey, now())?;
                store.follow(&code, account, now())?.ok_or(Failure::Link)?
            }
            Claim::Page(id) => {
                let page = store.page(&id, now())?.ok_or(Failure::Link)?;
                let is_free = page.account.is_none();
                let server = page.servers.first().filter(|_| is_free);
                let server = *server.ok_or(Failure::Link)?;
                store.add_account(account, &name, &passkey, now())?;
                store.claim_page(&id, account)?;
                server
            }
        }
    };
    let cookie = panel.begin_session(account)?;
    Ok((cookie, Json(json!({ "server": hex::encode(server) }))))
}

async fn begin_sign_in(State(panel): Shared) -> Reply {
    let begun = panel.webauthn.start_discoverable_authentication();
    let (options, state) = begun.map_err(|error| anyhow!(error))?;
    let options = serde_json::to_value(options).map_err(|error| anyhow!(error))?;
    let id = panel.ceremonies.add(Ceremony::SignIn(state));
    Ok(Json(json!({ "id": id, "options": options["publicKey"] })))
}

async fn finish_sign_in(
    State(panel): Shared,
    body: Body<Confirmed<PublicKeyCredential>>,
) -> Result<impl IntoResponse, Failure> {
    let Json(Confirmed { id, credential }) = body?;
    let Some(Ceremony::SignIn(state)) = panel.ceremonies.take(&id) else {
        return Err(Failure::Passkey);
    };
    let webauthn = &panel.webauthn;
    let (account, key) = webauthn
        .identify_discoverable_authentication(&credential)
        .map_err(|_| Failure::Passkey)?;
    let passkey = panel.store().passkey(account, key)?;
    let mut passkey = passkey.ok_or(Failure::Passkey)?;
    let result = webauthn
        .finish_discoverable_authentication_v2(&credential, state, &passkey)
        .map_err(|_| Failure::Passkey)?;
    if passkey.update_credential(&result) == Some(true) {
        panel.store().update_passkey(&passkey)?;
    }
    Ok((panel.begin_session(account)?, Json(json!({}))))
}

async fn sign_out(State(panel): Shared, headers: HeaderMap) -> Result<impl IntoResponse, Failure> {
    if let Some(token) = panel.token(SESSION, &headers) {
        panel.store().end_session(token)?;
    }
    Ok((panel.cookie(SESSION, "", 0), Json(json!({}))))
}

async fn me(State(panel): Shared, Person(account): Person) -> Reply {
    let servers = panel.store().servers(account)?;
    let servers = servers.into_iter().map(|membership| {
        json!({
            "id": hex::encode(membership.server),
            "name": membership.overview.as_ref().map(|overview| overview["name"].clone()),
            "role": membership.role,
            "is_here": panel.nodes.get(&membership.server).is_some(),
        })
    });
    Ok(Json(json!({ "servers": servers.collect::<Vec<_>>() })))
}

/// Does not use the link up, because programs open links to show a preview.
async fn look_at_link(State(panel): Shared, Path(code): Path<String>) -> Reply {
    let (server, role) = panel.store().link(&code, now())?.ok_or(Failure::Link)?;
    let name = panel.name_of(&server).await;
    Ok(Json(json!({ "name": name, "role": role })))
}

async fn follow_link(
    State(panel): Shared,
    Person(account): Person,
    Path(code): Path<String>,
) -> Reply {
    let server = panel.store().follow(&code, account, now())?;
    let server = server.ok_or(Failure::Link)?;
    Ok(Json(json!({ "server": hex::encode(server) })))
}

// Servers

fn server_id(text: &str) -> Result<ServerId, Failure> {
    let mut id = [0; 32];
    hex::decode_to_slice(text, &mut id).map_err(|_| Failure::NotFound)?;
    Ok(id)
}

impl Panel {
    fn allow(
        &self,
        Person(account): &Person,
        server: &str,
        role: Role,
    ) -> Result<ServerId, Failure> {
        let server = server_id(server)?;
        match self.store().role(&server, *account)? {
            None => Err(Failure::NotFound),
            Some(present) if present < role => Err(Failure::NotAllowed),
            Some(_) => Ok(server),
        }
    }

    async fn ask(
        &self,
        server: &ServerId,
        method: &'static str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, Failure> {
        let node = self.nodes.get(server).ok_or(Failure::Away)?;
        let (status, body) = node.ask(method, path.to_owned(), body).await?;
        match status {
            200..300 => Ok(body),
            _ => Err(Failure::Refused(status, body)),
        }
    }

    /// Asks the server, or says what it said last.
    pub(crate) async fn overview(&self, server: &ServerId) -> Result<Option<Value>, Failure> {
        match self.ask(server, "GET", "/api/overview", None).await {
            Ok(overview) => {
                self.store().keep_overview(server, &overview)?;
                Ok(Some(overview))
            }
            Err(Failure::Away) => Ok(None),
            Err(failure) => Err(failure),
        }
    }

    async fn name_of(&self, server: &ServerId) -> String {
        let overview = self.overview(server).await.ok().flatten();
        let overview = overview.or_else(|| self.store().known(server).ok()?.overview);
        let name = overview.and_then(|overview| Some(overview["name"].as_str()?.to_owned()));
        name.unwrap_or_default()
    }

    /// Tells a server the bans that wait for it, in the order they were made.
    /// Returns what it answered about each.
    pub(crate) async fn pass_on_bans(&self, server: &ServerId) -> Vec<(i64, u16, Value)> {
        let mut told = Vec::new();
        let Some(node) = self.nodes.get(server) else {
            return told;
        };
        let _one_after_another = node.decisions().await;
        let waiting = self.store().waiting(server);
        let waiting = waiting.unwrap_or_else(|error| {
            eprintln!("the waiting bans cannot be read: {error:#}");
            Vec::new()
        });
        for Waiting {
            number,
            player,
            ban,
            ..
        } in waiting
        {
            let answer = match ban {
                Some(ban) => node.ask("POST", "/api/bans".into(), Some(ban)).await,
                None => {
                    let path = format!("/api/bans/{player}");
                    node.ask("DELETE", path, None).await
                }
            };
            // Without a clear answer it stays. To say it twice does no harm.
            let Ok((status @ 0..500, body)) = answer else {
                break;
            };
            if let Err(error) = self.store().told(number) {
                eprintln!("a ban will be passed on again: {error:#}");
            }
            told.push((number, status, body));
        }
        told
    }

    /// Remembers a decision about a player and passes it on. Returns whether it
    /// still waits for the server.
    async fn decide(
        &self,
        server: &ServerId,
        player: String,
        nickname: Option<String>,
        ban: Option<Value>,
    ) -> Reply {
        let is_lifted = ban.is_none();
        let waiting = Waiting {
            number: 0,
            player,
            nickname,
            ban,
        };
        let number = self.store().wait(server, &waiting)?;
        let told = self.pass_on_bans(server).await;
        match told.into_iter().find(|(told, ..)| *told == number) {
            None => Ok(Json(
                json!({ "is_waiting": self.is_waiting(server, number)? }),
            )),
            Some((_, 200..300, _)) => Ok(Json(json!({ "is_waiting": false }))),
            // It had ended already.
            Some((_, 404, _)) if is_lifted => Ok(Json(json!({ "is_waiting": false }))),
            Some((_, status, body)) => Err(Failure::Refused(status, body)),
        }
    }

    /// Somebody else may have passed it on at the same time.
    fn is_waiting(&self, server: &ServerId, number: i64) -> anyhow::Result<bool> {
        let waiting = self.store().waiting(server)?;
        Ok(waiting.iter().any(|waiting| waiting.number == number))
    }
}

async fn overview(State(panel): Shared, person: Person, Path(server): Path<String>) -> Reply {
    let id = panel.allow(&person, &server, Role::Bans)?;
    let present = panel.overview(&id).await?;
    let is_here = present.is_some();
    let reachable = match (&present, panel.nodes.get(&id)) {
        (Some(overview), Some(node)) => node.is_reachable(overview).await,
        _ => None,
    };
    let known = panel.store().known(&id)?;
    Ok(Json(json!({
        "is_here": is_here,
        "seen": known.seen,
        "overview": known.overview,
        "is_reachable": reachable,
        "is_open": panel.listing().is_open,
        "is_approved": panel.listing().is_approved(&id),
        "is_refused": panel.listing().is_refused(&id),
        "is_phrase_saved": known.phrase_saved,
    })))
}

#[derive(Deserialize)]
struct Listing {
    #[serde(default)]
    find: String,
    #[serde(default)]
    page: u32,
}

async fn players(
    State(panel): Shared,
    person: Person,
    Path(server): Path<String>,
    Query(listing): Query<Listing>,
) -> Reply {
    let id = panel.allow(&person, &server, Role::Bans)?;
    let find: String = webauthn_rs::prelude::Url::parse_with_params(
        "http://x/api/players",
        [
            ("find", listing.find.as_str()),
            ("page", &listing.page.to_string()),
        ],
    )
    .map(|url| format!("{}?{}", url.path(), url.query().unwrap_or_default()))
    .map_err(|_| Failure::Malformed)?;
    Ok(Json(panel.ask(&id, "GET", &find, None).await?))
}

async fn bans(
    State(panel): Shared,
    person: Person,
    Path(server): Path<String>,
    Query(listing): Query<Listing>,
) -> Reply {
    let id = panel.allow(&person, &server, Role::Bans)?;
    let path = format!("/api/bans?page={}", listing.page);
    let mut bans = match panel.ask(&id, "GET", &path, None).await {
        Ok(bans) => {
            if listing.page == 0 {
                panel.store().keep_bans(&id, &bans)?;
            }
            bans
        }
        Err(Failure::Away) if listing.page == 0 => {
            let known = panel.store().known(&id)?.bans;
            known.unwrap_or_else(|| json!({ "items": [], "has_more": false }))
        }
        Err(failure) => return Err(failure),
    };
    bans["waiting"] = json!(panel.store().waiting(&id)?);
    Ok(Json(bans))
}

#[derive(Deserialize)]
struct NewBan {
    player: String,
    #[serde(default)]
    nickname: Option<String>,
    reason: String,
    days: Option<u64>,
}

/// The way the server writes players.
fn player_id(text: &str) -> Result<String, Failure> {
    let mut player = [0; 32];
    hex::decode_to_slice(text, &mut player).map_err(|_| Failure::Malformed)?;
    Ok(hex::encode(player))
}

async fn ban(
    State(panel): Shared,
    person: Person,
    Path(server): Path<String>,
    body: Body<NewBan>,
) -> Reply {
    let id = panel.allow(&person, &server, Role::Bans)?;
    let Json(ban) = body?;
    let player = player_id(&ban.player)?;
    let told = json!({ "player": player, "reason": ban.reason, "days": ban.days });
    let nickname = ban.nickname.filter(|name| name.chars().count() <= 64);
    panel.decide(&id, player, nickname, Some(told)).await
}

#[derive(Deserialize)]
struct Lifted {
    nickname: Option<String>,
}

async fn lift_ban(
    State(panel): Shared,
    person: Person,
    Path((server, player)): Path<(String, String)>,
    Query(lifted): Query<Lifted>,
) -> Reply {
    let id = panel.allow(&person, &server, Role::Bans)?;
    let nickname = lifted.nickname.filter(|name| name.chars().count() <= 64);
    panel.decide(&id, player_id(&player)?, nickname, None).await
}

async fn card(State(panel): Shared, person: Person, Path(server): Path<String>) -> Reply {
    let id = panel.allow(&person, &server, Role::Full)?;
    let mut card = panel.ask(&id, "GET", "/api/card", None).await?;
    let listing = panel.listing();
    let pictures = listing.pictures(&id, &card);
    card["review"] = json!({ "is_open": listing.is_open, "pictures": pictures });
    drop(listing);
    Ok(Json(card))
}

async fn change_card(
    State(panel): Shared,
    person: Person,
    Path(server): Path<String>,
    body: Body<Value>,
) -> Reply {
    let id = panel.allow(&person, &server, Role::Full)?;
    Ok(Json(
        panel.ask(&id, "PUT", "/api/card", Some(body?.0)).await?,
    ))
}

async fn updates(State(panel): Shared, person: Person, Path(server): Path<String>) -> Reply {
    let id = panel.allow(&person, &server, Role::Full)?;
    Ok(Json(panel.ask(&id, "GET", "/api/updates", None).await?))
}

async fn change_updates(
    State(panel): Shared,
    person: Person,
    Path(server): Path<String>,
    body: Body<Value>,
) -> Reply {
    let id = panel.allow(&person, &server, Role::Full)?;
    let answer = panel.ask(&id, "PUT", "/api/updates", Some(body?.0));
    Ok(Json(answer.await?))
}

async fn phrase_saved(State(panel): Shared, person: Person, Path(server): Path<String>) -> Reply {
    let id = panel.allow(&person, &server, Role::Owner)?;
    panel.store().set_phrase_saved(&id)?;
    Ok(Json(json!({})))
}

// Who else manages a server

async fn members(State(panel): Shared, person: Person, Path(server): Path<String>) -> Reply {
    let id = panel.allow(&person, &server, Role::Owner)?;
    let members = panel.store().members(&id)?;
    let members = members.into_iter().map(|member| {
        json!({
            "id": member.account,
            "name": member.name,
            "role": member.role,
            "is_you": member.account == person.0,
        })
    });
    Ok(Json(json!({ "items": members.collect::<Vec<_>>() })))
}

#[derive(Deserialize)]
struct Invitation {
    /// Whether the person may change the server as well as ban.
    is_full: bool,
}

async fn invite(
    State(panel): Shared,
    person: Person,
    Path(server): Path<String>,
    body: Body<Invitation>,
) -> Reply {
    let id = panel.allow(&person, &server, Role::Owner)?;
    let role = if body?.is_full {
        Role::Full
    } else {
        Role::Bans
    };
    let link = panel.make_link(&id, role, INVITATION_LIFETIME)?;
    Ok(Json(json!({ "link": link })))
}

async fn remove_member(
    State(panel): Shared,
    person: Person,
    Path((server, account)): Path<(String, Uuid)>,
) -> Reply {
    let id = panel.allow(&person, &server, Role::Owner)?;
    if account == person.0 {
        return Err(Failure::NotAllowed);
    }
    panel.store().remove_member(&id, account)?;
    Ok(Json(json!({})))
}

/// Takes the server from the list and forgets who manages it. A new link from
/// its machine brings it back.
async fn disconnect(State(panel): Shared, person: Person, Path(server): Path<String>) -> Reply {
    let id = panel.allow(&person, &server, Role::Owner)?;
    let mut card = panel.ask(&id, "GET", "/api/card", None).await?;
    if card["is_public"] == true {
        card["is_public"] = false.into();
        panel.ask(&id, "PUT", "/api/card", Some(card)).await?;
    }
    panel.store().remove_server(&id)?;
    Ok(Json(json!({})))
}
