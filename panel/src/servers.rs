//! The servers that the site shows, in `GET /servers.json`.
//!
//! Browsers cannot ask the Hubs, whose certificates no authority has signed. So the
//! panel asks them every minute and gives the site what the launcher would show:
//! servers with a node, and those from the official lists of their multiplayers.
//! `opentrack-approved` decides which ones, here as in the launcher.
//!
//! There are no addresses in it. Players join through the launcher.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use crustline_approved::Approved;
use crustline_client::catalog::merge;
use crustline_client::gather::{Outcome, Question, gather};
use crustline_client::hub::HubClient;
use crustline_core::announcement::{Announcement, Purpose};
use crustline_core::picture::{Picture, PictureHash, Size};
use crustline_core::record::Network;
use crustline_net::hub::{HubAddress, HubConnector};
use opentrack_approved::{Key, List, Word, outside};
use serde::Serialize;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::timeout_at;

use crate::{Panel, now};

/// How often the Hubs are asked.
pub const EVERY: Duration = Duration::from_secs(60);
const PATIENCE: Duration = Duration::from_secs(10);
/// For how long an old answer stands in for a Hub that is silent.
const KEPT: Duration = Duration::from_secs(10 * 60);
const MAX_TEXT: usize = 100;
/// How many pictures one Hub is asked for at the same time.
const AT_ONCE: usize = 8;

/// What servers announce as their game, and the name of its multiplayer. The same
/// games as in `brand.json` of the launcher, which shows no others.
const PLATFORMS: [(&str, &str); 5] = [
    ("mp.sawgrass", "Sawgrass"),
    ("app.fastermp", "FasterMP"),
    ("tech.americasm", "AmericasM"),
    ("mp.revive", "ReVIved-MP"),
    ("app.vimp", "VI-MP"),
];

/// The README of the repository describes the fields.
#[derive(Debug, Serialize)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub game: &'static str,
    pub platform: &'static str,
    pub modes: Vec<String>,
    pub languages: Vec<String>,
    pub players: u64,
    pub max_players: u64,
    pub image: Option<String>,
    /// The file of `image`.
    #[serde(skip)]
    pub picture: Option<PictureHash>,
    /// Opens the launcher.
    pub connect_url: String,
    /// It runs no node.
    pub is_outside: bool,
    /// It asks for a password.
    pub is_locked: bool,
}

impl Server {
    fn new(id: [u8; 32], game: &str, name: &str, players: u64, max_players: u64) -> Option<Self> {
        let (_, platform) = PLATFORMS.iter().find(|(known, _)| *known == game)?;
        let id = hex::encode(id);
        Some(Self {
            connect_url: format!("opentrack://server/{id}"),
            id,
            name: clean(name),
            description: None,
            game: "gta-vi",
            platform,
            modes: Vec::new(),
            languages: Vec::new(),
            players,
            max_players,
            image: None,
            picture: None,
            is_outside: false,
            is_locked: false,
        })
    }

    /// A server with a node, as far as the owner of OpenTrack lets it be seen.
    fn connected(list: &List, id: [u8; 32], said: &Announcement) -> Option<Self> {
        let none = Default::default();
        let card = match list.word(&id, &said.game, &said.name) {
            Word::Hidden => return None,
            Word::Free | Word::New => &none,
            Word::Card(card) => card,
        };
        let text = |own, said| opentrack_approved::text(own, said).map(|text| clean(&text));
        let name = text(card.name.as_ref(), Some(&said.name))?;
        // Only pictures that the owner has looked at.
        let image = card.picture.and_then(|hash| {
            let folder = list.pictures.first()?;
            Some(folder.join(&hash.to_string()).ok()?.into())
        });
        Some(Self {
            description: text(card.summary.as_ref(), said.about.summary.as_ref()),
            modes: text(card.mode.as_ref(), said.about.mode.as_ref())
                .into_iter()
                .collect(),
            languages: said.about.languages.clone(),
            image,
            picture: card.picture.map(|hash| PictureHash(hash.0)),
            ..Self::new(id, &said.game, &name, said.players, said.max_players)?
        })
    }
}

fn picture_hash(text: &str) -> Option<PictureHash> {
    let mut hash = [0; 32];
    hex::decode_to_slice(text, &mut hash).ok()?;
    Some(PictureHash(hash))
}

/// Without what could reorder a line or hide something in it.
fn clean(text: &str) -> String {
    let is_harmful = |c: char| {
        c.is_control()
            || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let kept: String = text.chars().filter(|c| !is_harmful(*c)).collect();
    let words: Vec<_> = kept.split_whitespace().collect();
    words.join(" ").chars().take(MAX_TEXT).collect()
}

/// What the launcher would show, with the most players first.
pub fn shown(
    list: &List,
    connected: &[([u8; 32], Announcement)],
    others: &[outside::Server],
) -> Vec<Server> {
    let nodes: Vec<_> = connected
        .iter()
        .flat_map(|(id, said)| {
            let there = said.endpoints.iter();
            let there = there.filter(|endpoint| endpoint.purpose == Purpose::Game);
            there.map(move |there| {
                let address = outside::address(&there.host, there.port);
                (id, said.game.as_str(), address)
            })
        })
        .collect();
    let own = connected
        .iter()
        .filter_map(|(id, said)| Server::connected(list, *id, said));
    let others = others
        .iter()
        .filter(|server| server.is_shown(list, nodes.iter().cloned()))
        .filter_map(|server| {
            let (players, places) = (server.players, server.max_players);
            let shown = Server::new(server.id(), &server.game, &server.name, players, places)?;
            Some(Server {
                is_outside: true,
                is_locked: server.locked,
                // From the official list. The owner can refuse the whole server.
                picture: server.picture.as_deref().and_then(picture_hash),
                ..shown
            })
        });
    let mut servers: Vec<_> = own.chain(others).collect();
    servers.sort_by_key(|server| (server.is_outside, Reverse(server.players)));
    servers
}

/// The last answer of the Hubs, and when it came.
struct Known<T>(Option<(Instant, Vec<T>)>);

impl<T> Known<T> {
    fn learn(&mut self, answer: Result<Vec<T>>) {
        match answer {
            Ok(answer) => self.0 = Some((Instant::now(), answer)),
            Err(error) => eprintln!("the site keeps its last servers: {error:#}"),
        }
    }

    fn get(&self) -> Option<&[T]> {
        let (at, known) = self.0.as_ref()?;
        (at.elapsed() < KEPT).then_some(known)
    }
}

pub struct Hubs {
    addresses: Vec<HubAddress>,
    network: Network,
    keys: Vec<Key>,
    connected: Known<([u8; 32], Announcement)>,
    others: Known<outside::Server>,
}

impl Hubs {
    pub fn new(addresses: Vec<HubAddress>, network: Network, keys: Vec<Key>) -> Self {
        Self {
            addresses,
            network,
            keys,
            connected: Known(None),
            others: Known(None),
        }
    }

    /// Asks the Hubs and gives the panel what the site may show. Returns whether
    /// there is anything.
    pub async fn round(&mut self, panel: &Panel) -> bool {
        let (connected, others) = tokio::join!(self.ask_connected(), self.ask_others());
        self.connected.learn(connected);
        self.others.learn(others);
        let list = panel.approved_file();
        let list = list.and_then(|file| List::read(&file, &self.keys, self.network.0).ok());
        // Without the list, nobody knows what may be shown.
        let servers = list.zip(self.connected.get()).map(|(list, connected)| {
            shown(&list, connected, self.others.get().unwrap_or_default())
        });
        let page = match servers {
            Some(mut servers) => {
                let wanted = servers.iter().filter_map(|server| server.picture);
                self.fetch_pictures(panel, wanted.collect()).await;
                for server in &mut servers {
                    if let Some(address) = server.picture.and_then(|it| panel.picture_url(it)) {
                        server.image = Some(address);
                    }
                }
                Some(serde_json::json!({ "updated_at": now(), "servers": servers }).to_string())
            }
            None => None,
        };
        let is_known = page.is_some();
        *panel.page_of_servers() = page.map(Bytes::from);
        is_known
    }

    /// Lets the panel have exactly these pictures, as far as a Hub has them. What is
    /// missing is asked for again in the next round.
    pub async fn fetch_pictures(&self, panel: &Panel, wanted: Vec<PictureHash>) {
        panel.pictures().retain(|hash, _| wanted.contains(hash));
        let mut tasks = JoinSet::new();
        let missing: HashSet<_> = {
            let known = panel.pictures();
            let missing = wanted.into_iter().filter(|hash| !known.contains_key(hash));
            missing.collect()
        };
        for hub in &self.addresses {
            let hub = Arc::new(HubConnector::new(hub.clone(), self.network));
            let places = Arc::new(Semaphore::new(AT_ONCE));
            for hash in missing.iter().copied() {
                let (hub, places) = (hub.clone(), places.clone());
                tasks.spawn(async move {
                    let _place = places.acquire().await.ok()?;
                    hub.picture(hash, Size::List).await.ok()?
                });
            }
        }
        let deadline = tokio::time::Instant::now() + PATIENCE;
        while let Ok(Some(answer)) = timeout_at(deadline, tasks.join_next()).await {
            if let Ok(Some(picture)) = answer {
                panel.pictures().insert(picture.hash(), picture);
            }
        }
    }

    async fn ask_connected(&self) -> Result<Vec<([u8; 32], Announcement)>> {
        let hubs = self.addresses.iter();
        let hubs = hubs.map(|hub| HubClient::new(hub.clone(), self.network));
        let answers = gather(hubs.collect(), &Question::Servers(None), PATIENCE).await;
        let is_complete = |outcome: &Outcome| matches!(outcome, Outcome::Complete);
        let has_answer = answers.iter().any(|it| is_complete(&it.outcome));
        anyhow::ensure!(has_answer, "no Hub has told all its servers");
        let entries: Vec<_> = answers.into_iter().map(|answer| answer.entries).collect();
        let servers = merge(self.network, &entries, now()).servers.into_iter();
        Ok(servers.map(|it| (it.id.0, it.announcement)).collect())
    }

    async fn ask_others(&self) -> Result<Vec<outside::Server>> {
        let asks: Vec<_> = self.addresses.iter().map(|hub| self.ask(hub)).collect();
        let servers = outside::ask(&asks).await;
        // A Hub that has just started has nothing yet.
        (!servers.is_empty())
            .then_some(servers)
            .context("no Hub has servers without a node")
    }

    fn ask(&self, hub: &HubAddress) -> opentrack_approved::Ask {
        let hub = Arc::new(HubConnector::new(hub.clone(), self.network));
        Arc::new(move || {
            let hub = hub.clone();
            Box::pin(async move { hub.get(outside::PATH, outside::QUESTION).await.ok()? })
        })
    }
}

impl Panel {
    /// The signed list as it came, once there is one.
    fn approved_file(&self) -> Option<Vec<u8>> {
        let approved = self.approved();
        approved.as_ref().map(|list: &Approved| list.file().into())
    }

    /// Where the panel has the picture, if it does.
    fn picture_url(&self, hash: PictureHash) -> Option<String> {
        let is_here = self.pictures().contains_key(&hash);
        is_here.then(|| format!("{}/servers/pictures/{}", self.origin, hex::encode(hash.0)))
    }
}

pub fn router() -> Router<Arc<Panel>> {
    Router::new()
        .route("/servers.json", get(page))
        .route("/servers/pictures/{hash}", get(picture))
}

/// Pictures by their SHA-256: those that the owner of OpenTrack has approved, and those
/// of the official lists.
pub type Pictures = HashMap<PictureHash, Picture>;

async fn picture(State(panel): State<Arc<Panel>>, Path(name): Path<String>) -> Response {
    let found = picture_hash(&name).and_then(|hash| panel.pictures().get(&hash).cloned());
    let Some(picture) = found else {
        return (StatusCode::NOT_FOUND, [(header::CACHE_CONTROL, "no-store")]).into_response();
    };
    let headers = [
        (header::CONTENT_TYPE, picture.format().media_type()),
        // Another picture has another name.
        (header::CACHE_CONTROL, "public, max-age=86400, immutable"),
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    (headers, picture.into_bytes()).into_response()
}

/// Public, so any site may read it.
async fn page(State(panel): State<Arc<Panel>>) -> Response {
    let Some(page) = panel.page_of_servers().clone() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            [
                (header::CACHE_CONTROL, "no-store"),
                (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
            ],
        )
            .into_response();
    };
    let headers = [
        (header::CONTENT_TYPE, "application/json"),
        (header::CACHE_CONTROL, "public, max-age=30"),
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    (headers, page).into_response()
}
