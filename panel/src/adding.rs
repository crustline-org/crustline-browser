//! The page on which somebody adds servers.
//!
//! It shows a command with a short code. The installer that this command starts
//! tells the panel how it goes and asks questions, and the page shows both. As
//! soon as a server is connected, it belongs to whoever has the page. That is
//! the browser with the cookie: the code alone only lets servers in.
//!
//! The protocol is described in docs/remote-panel.md of crustline-core.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::task::JoinSet;

use crate::owners::{Failure, Person};
use crate::store::{Page, PageId, ServerId};
use crate::{Panel, now, secret};

/// The name of the cookie.
const PAGE: &str = "add";
/// Long enough to add the servers on other machines later.
const LIFETIME: u64 = 30 * 24 * 60 * 60_000;
/// How long an installer waits for an answer. Proxies cut longer silences.
const HOLD: Duration = Duration::from_secs(25);
/// An installer that says nothing for so long has ended long ago.
const FORGOTTEN: Duration = Duration::from_secs(24 * 60 * 60);
/// After this silence, a new start of the command takes its place.
const SILENCE: Duration = Duration::from_secs(60);
const MAX_RUNS: usize = 20;
/// The names and directories of some dozen servers.
const MAX_REPORT: usize = 64 * 1024;

/// What the installers on the machines of the owners do now.
#[derive(Default)]
pub struct Installers {
    pages: Mutex<HashMap<PageId, Vec<Run>>>,
    answered: Notify,
}

struct Run {
    report: Report,
    contact: Instant,
    /// The question and what the owner said.
    answer: Option<(u64, Value)>,
}

#[derive(Deserialize)]
struct Report {
    code: String,
    run: String,
    step: String,
    servers: Vec<Found>,
    question: Option<u64>,
    restart_at: Option<i64>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct Found {
    name: String,
    directory: String,
    port: u16,
    #[serde(default)]
    link: Option<String>,
}

impl Run {
    fn has_ended(&self) -> bool {
        matches!(self.report.step.as_str(), "done" | "restart_yourself")
    }

    fn show(&self) -> Value {
        let servers = self.report.servers.iter().map(|server| {
            json!({ "name": server.name, "directory": server.directory, "port": server.port })
        });
        let answered = self.answer.as_ref().map(|(question, _)| *question);
        json!({
            "run": self.report.run,
            "step": self.report.step,
            "servers": servers.collect::<Vec<_>>(),
            "question": self.report.question.filter(|question| Some(*question) != answered),
            "restart_at": self.report.restart_at,
            "error": self.report.error,
            "silent": self.contact.elapsed().as_secs(),
        })
    }
}

impl Installers {
    fn pages(&self) -> MutexGuard<'_, HashMap<PageId, Vec<Run>>> {
        self.pages.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn tidy(&self) {
        self.pages().retain(|_, runs| {
            runs.retain(|run| run.contact.elapsed() < FORGOTTEN);
            !runs.is_empty()
        });
    }

    fn take(&self, page: PageId, report: Report) {
        let mut pages = self.pages();
        let runs = pages.entry(page).or_default();
        if let Some(known) = runs.iter_mut().find(|run| run.report.run == report.run) {
            known.report = report;
            known.contact = Instant::now();
            return;
        }
        // The owner has tried again.
        runs.retain(|run| {
            run.has_ended() || (run.report.step != "failed" && run.contact.elapsed() < SILENCE)
        });
        if runs.len() >= MAX_RUNS {
            runs.remove(0);
        }
        runs.push(Run {
            report,
            contact: Instant::now(),
            answer: None,
        });
    }

    async fn answer(&self, page: &PageId, run: &str, question: u64) -> Option<Value> {
        let end = tokio::time::Instant::now() + HOLD;
        loop {
            let answered = self.answered.notified();
            {
                let mut pages = self.pages();
                let runs = pages.get_mut(page)?;
                let run = runs.iter_mut().find(|known| known.report.run == run)?;
                run.contact = Instant::now();
                if let Some((known, answer)) = &run.answer
                    && *known == question
                {
                    return Some(answer.clone());
                }
            }
            tokio::time::timeout_at(end, answered).await.ok()?;
        }
    }
}

type Shared = State<Arc<Panel>>;
type Reply = Result<Json<Value>, Failure>;

/// For the installers. They have no session and no cookie.
pub fn installers() -> Router<Arc<Panel>> {
    Router::new()
        .route("/crustline/v1/panel/setup", post(report))
        .layer(DefaultBodyLimit::max(MAX_REPORT))
}

/// For the browser.
pub fn pages() -> Router<Arc<Panel>> {
    Router::new()
        .route("/add", get(show).post(open))
        .route("/add/answer", post(answer))
        .route("/add/claim", post(claim))
}

async fn report(
    State(panel): Shared,
    Json(mut report): Json<Report>,
) -> Result<Json<Value>, StatusCode> {
    let failed = |error: anyhow::Error| {
        eprintln!("an installer is not heard: {error:#}");
        StatusCode::INTERNAL_SERVER_ERROR
    };
    let page = panel.store().page_with_code(&report.code, now());
    let Some(page) = page.map_err(failed)? else {
        return Ok(Json(json!({ "is_known": false, "answer": null })));
    };
    let start = format!("{}/", panel.origin);
    for server in &mut report.servers {
        // It is used up here and never shown.
        if let Some(link) = server.link.take()
            && let Some(link) = link.strip_prefix(&start)
        {
            let added = panel.store().add_to_page(&page, link, now());
            added.map_err(failed)?;
        }
    }
    let (run, question) = (report.run.clone(), report.question);
    panel.installers.take(page, report);
    let answer = match question {
        Some(question) => panel.installers.answer(&page, &run, question).await,
        None => None,
    };
    Ok(Json(json!({ "is_known": true, "answer": answer })))
}

impl Panel {
    /// The page of this browser.
    pub(crate) fn page(&self, headers: &HeaderMap) -> Result<(PageId, Page), Failure> {
        let token = self.token(PAGE, headers).ok_or(Failure::NotFound)?;
        let id = secret::hash(token);
        let page = self.store().page(&id, now())?;
        Ok((id, page.ok_or(Failure::NotFound)?))
    }

    async fn show_page(self: Arc<Self>, id: PageId, page: Page) -> Value {
        let mut servers = JoinSet::new();
        for (at, server) in page.servers.into_iter().enumerate() {
            let panel = self.clone();
            servers.spawn(async move { (at, panel.show_server(server).await) });
        }
        let mut servers = servers.join_all().await;
        servers.sort_by_key(|(at, _)| *at);
        let servers: Vec<_> = servers.into_iter().map(|(_, server)| server).collect();
        let runs = self.installers.pages();
        let runs = runs.get(&id).map(|runs| runs.iter().map(Run::show));
        json!({
            "code": page.code,
            "is_open": self.listing().is_open,
            "is_claimed": page.account.is_some(),
            "servers": servers,
            "runs": runs.into_iter().flatten().collect::<Vec<_>>(),
        })
    }

    async fn show_server(&self, id: ServerId) -> Value {
        let present = self.overview(&id).await.ok().flatten();
        let is_reachable = match (&present, self.nodes.get(&id)) {
            (Some(overview), Some(node)) => node.is_reachable(overview).await,
            _ => None,
        };
        let is_here = present.is_some();
        let known = || self.store().known(&id).ok()?.overview;
        let overview = present.or_else(known).unwrap_or_default();
        json!({
            "id": hex::encode(id),
            "name": overview["name"],
            "game": overview["game"],
            "max_players": overview["max_players"],
            "is_public": overview["visibility"] == "public",
            "is_here": is_here,
            "is_reachable": is_reachable,
            "port": door_port(&overview),
        })
    }
}

fn door_port(overview: &Value) -> Option<u64> {
    let addresses = overview["addresses"].as_array()?;
    let door = addresses
        .iter()
        .find(|address| address["purpose"] == "sign_in")?;
    door["port"].as_u64()
}

#[derive(Deserialize)]
struct Opening {
    /// Whether to begin anew although this browser has a page.
    #[serde(default)]
    is_new: bool,
}

async fn open(
    State(panel): Shared,
    headers: HeaderMap,
    body: Result<Json<Opening>, JsonRejection>,
) -> Result<([(header::HeaderName, String); 1], Json<Value>), Failure> {
    let Json(Opening { is_new }) = body?;
    if !is_new
        && let (Ok((id, page)), Some(token)) = (panel.page(&headers), panel.token(PAGE, &headers))
    {
        let cookie = panel.cookie(PAGE, token, LIFETIME);
        return Ok((cookie, Json(panel.show_page(id, page).await)));
    }
    let token = secret::token();
    let id = secret::hash(&token);
    let page = {
        let store = panel.store();
        store.add_page(&id, &secret::short_code(), now() + LIFETIME)?;
        store.page(&id, now())?.ok_or(Failure::NotFound)?
    };
    let cookie = panel.cookie(PAGE, &token, LIFETIME);
    Ok((cookie, Json(panel.show_page(id, page).await)))
}

async fn show(State(panel): Shared, headers: HeaderMap) -> Reply {
    let (id, page) = panel.page(&headers)?;
    Ok(Json(panel.show_page(id, page).await))
}

#[derive(Deserialize)]
struct Answer {
    run: String,
    question: u64,
    answer: Value,
}

/// The installer checks what the answer means. It accepts only a choice of the
/// servers that it has found, and a time.
async fn answer(
    State(panel): Shared,
    headers: HeaderMap,
    body: Result<Json<Answer>, JsonRejection>,
) -> Result<impl IntoResponse, Failure> {
    let (id, _) = panel.page(&headers)?;
    let Json(Answer {
        run,
        question,
        answer,
    }) = body?;
    {
        let mut pages = panel.installers.pages();
        let mut runs = pages.get_mut(&id).into_iter().flatten();
        let run = runs.find(|known| known.report.run == run);
        let run = run.filter(|run| run.report.question == Some(question));
        run.ok_or(Failure::Away)?.answer = Some((question, answer));
    }
    panel.installers.answered.notify_waiters();
    Ok(Json(json!({})))
}

/// Somebody who has an account already takes the servers of the page over.
async fn claim(State(panel): Shared, Person(account): Person, headers: HeaderMap) -> Reply {
    let (id, page) = panel.page(&headers)?;
    if page.account.is_some_and(|owner| owner != account) {
        return Err(Failure::NotAllowed);
    }
    panel.store().claim_page(&id, account)?;
    Ok(Json(json!({})))
}
