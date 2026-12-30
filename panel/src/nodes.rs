//! The side of the servers. Each node connects to the panel by itself, proves
//! its ServerID and then asks again and again what it has to do.
//!
//! The protocol is described in docs/remote-panel.md of crustline-core.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::post;
use axum::{Json, Router};
use crustline_core::record::Network;
use crustline_core::remote_panel::Opening;
use crustline_net::hello::current_key;
use crustline_net::outgoing::is_public;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio::sync::{Notify, oneshot};
use tokio::time::timeout;

use crate::secret::{self, hash};
use crate::store::{Role, ServerId};
use crate::{Panel, now};

/// How long a node waits for something to do. Proxies cut longer silences.
const HOLD: Duration = Duration::from_secs(25);
/// After this long without a word, a node is away.
const SILENCE: Duration = Duration::from_secs(40);
/// The same for one that hung up, as it does before it starts again.
const HUNG_UP: Duration = Duration::from_secs(8);
/// How long an answer may take, also while the node restarts for it.
const ANSWER: Duration = Duration::from_secs(12);
const NONCE_LIFETIME: Duration = Duration::from_secs(60);
/// The oldest gives way to a new one.
const MAX_NONCES: usize = 20_000;
const MAX_MESSAGE: usize = 512 * 1024;
/// What one answer to a node may carry, in bytes.
const MAX_BATCH: usize = 256 * 1024;
const LINK_LIFETIME: u64 = 24 * 60 * 60_000;
/// How long the result of a try to reach a server is kept.
const REACH_LIFETIME: Duration = Duration::from_secs(60);
/// The same for a failure, because the owner may be opening the port just now.
const FAILURE_LIFETIME: Duration = Duration::from_secs(6);

#[derive(Default)]
pub struct Nodes {
    nonces: Mutex<VecDeque<([u8; 32], Instant)>>,
    linked: Mutex<Linked>,
}

#[derive(Default)]
struct Linked {
    servers: HashMap<ServerId, Arc<Node>>,
    sessions: HashMap<[u8; 32], ServerId>,
}

/// One server that is connected, or was a moment ago.
pub struct Node {
    session: [u8; 32],
    state: Mutex<Queue>,
    changed: Notify,
    /// Bans reach the server one after another.
    decisions: tokio::sync::Mutex<()>,
    reach: tokio::sync::Mutex<Option<(Instant, Option<bool>)>>,
}

struct Queue {
    requests: VecDeque<Request>,
    waiting: HashMap<u64, oneshot::Sender<Answer>>,
    next: u64,
    /// When the node last asked or was answered.
    contact: Instant,
    has_hung_up: bool,
    /// Another session has taken its place.
    is_closed: bool,
}

#[derive(Serialize)]
struct Request {
    id: u64,
    method: &'static str,
    path: String,
    body: Option<Value>,
}

#[derive(Deserialize)]
struct Answer {
    id: u64,
    status: u16,
    body: Option<Value>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Silent {
    /// The server has not heard of the request and never will.
    Away,
    /// The server may or may not have done it.
    NoAnswer,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Nodes {
    fn nonce(&self) -> [u8; 32] {
        let nonce = secret::random();
        let mut nonces = lock(&self.nonces);
        if nonces.len() >= MAX_NONCES {
            nonces.pop_front();
        }
        nonces.push_back((nonce, Instant::now()));
        nonce
    }

    /// Each number is good for one try.
    fn take_nonce(&self, nonce: &[u8; 32]) -> bool {
        let mut nonces = lock(&self.nonces);
        nonces.retain(|(_, made)| made.elapsed() < NONCE_LIFETIME);
        let found = nonces.iter().position(|(known, _)| known == nonce);
        found.is_some_and(|at| nonces.remove(at).is_some())
    }

    /// A node that starts again takes the place of its earlier session.
    fn open(&self, server: ServerId) -> String {
        let token = secret::token();
        let session = hash(&token);
        let node = Node {
            session,
            state: Mutex::new(Queue {
                requests: VecDeque::new(),
                waiting: HashMap::new(),
                next: 0,
                contact: Instant::now(),
                has_hung_up: false,
                is_closed: false,
            }),
            changed: Notify::new(),
            decisions: tokio::sync::Mutex::default(),
            reach: tokio::sync::Mutex::default(),
        };
        let mut linked = lock(&self.linked);
        if let Some(earlier) = linked.servers.insert(server, Arc::new(node)) {
            linked.sessions.remove(&earlier.session);
            earlier.close();
        }
        linked.sessions.insert(session, server);
        token
    }

    fn by_session(&self, headers: &HeaderMap) -> Result<(ServerId, Arc<Node>), StatusCode> {
        let token = headers.get(header::AUTHORIZATION);
        let token = token.and_then(|value| value.to_str().ok()?.strip_prefix("Bearer "));
        let session = hash(token.ok_or(StatusCode::UNAUTHORIZED)?);
        let linked = lock(&self.linked);
        let server = linked.sessions.get(&session);
        let server = *server.ok_or(StatusCode::UNAUTHORIZED)?;
        Ok((server, linked.servers[&server].clone()))
    }

    /// `None` while the server is away.
    pub fn get(&self, server: &ServerId) -> Option<Arc<Node>> {
        let node = lock(&self.linked).servers.get(server).cloned()?;
        node.is_here().then_some(node)
    }

    pub fn connected(&self) -> Vec<ServerId> {
        let linked = lock(&self.linked);
        let here = linked.servers.iter().filter(|(_, node)| node.is_here());
        here.map(|(server, _)| *server).collect()
    }

    /// Forgets those that have gone.
    pub fn tidy(&self) {
        let mut linked = lock(&self.linked);
        linked.servers.retain(|_, node| node.is_here());
        let Linked { servers, sessions } = &mut *linked;
        sessions.retain(|_, server| servers.contains_key(server));
    }
}

impl Node {
    fn is_here(&self) -> bool {
        let state = lock(&self.state);
        let patience = if state.has_hung_up { HUNG_UP } else { SILENCE };
        !state.is_closed && state.contact.elapsed() < patience
    }

    /// Whoever still waits hears that there is no answer.
    fn close(&self) {
        let mut state = lock(&self.state);
        state.is_closed = true;
        state.requests.clear();
        state.waiting.clear();
        self.changed.notify_waiters();
        self.changed.notify_one();
    }

    pub async fn ask(
        &self,
        method: &'static str,
        path: String,
        body: Option<Value>,
    ) -> Result<(u16, Value), Silent> {
        let (sender, answer) = oneshot::channel();
        let id = {
            let mut state = lock(&self.state);
            if state.is_closed {
                return Err(Silent::Away);
            }
            state.next += 1;
            let id = state.next;
            state.waiting.insert(id, sender);
            state.requests.push_back(Request {
                id,
                method,
                path,
                body,
            });
            id
        };
        self.changed.notify_one();
        let answered = tokio::select! {
            answered = timeout(ANSWER, answer) => answered.ok(),
            () = self.gone() => None,
        };
        if let Some(Ok(answer)) = answered {
            return Ok((answer.status, answer.body.unwrap_or(Value::Null)));
        }
        let mut state = lock(&self.state);
        state.waiting.remove(&id);
        let queued = state.requests.iter().position(|request| request.id == id);
        match queued {
            Some(at) => {
                state.requests.remove(at);
                Err(Silent::Away)
            }
            None => Err(Silent::NoAnswer),
        }
    }

    /// Waits until earlier bans have been passed on.
    pub async fn decisions(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.decisions.lock().await
    }

    fn hang_up(&self) {
        let mut state = lock(&self.state);
        state.contact = Instant::now();
        state.has_hung_up = true;
    }

    /// Completes when the node has been silent for too long.
    async fn gone(&self) {
        while self.is_here() {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    fn take_answers(&self, answers: Vec<Answer>) {
        let mut state = lock(&self.state);
        state.contact = Instant::now();
        state.has_hung_up = false;
        for answer in answers {
            if let Some(waiting) = state.waiting.remove(&answer.id) {
                let _ = waiting.send(answer);
            }
        }
    }

    async fn requests(&self) -> Result<Vec<Request>, StatusCode> {
        let end = tokio::time::Instant::now() + HOLD;
        let call = Call(self);
        loop {
            let changed = self.changed.notified();
            {
                let mut state = lock(&self.state);
                if state.is_closed {
                    return Err(StatusCode::UNAUTHORIZED);
                }
                let requests = state.take();
                if !requests.is_empty() || tokio::time::Instant::now() >= end {
                    state.contact = Instant::now();
                    std::mem::forget(call);
                    return Ok(requests);
                }
            }
            let _ = tokio::time::timeout_at(end, changed).await;
        }
    }

    /// Whether players can reach the door of the server from outside. `None` if
    /// there is no public address to try.
    pub async fn is_reachable(&self, overview: &Value) -> Option<bool> {
        let mut reach = self.reach.lock().await;
        if let Some((time, is_reachable)) = *reach {
            let lifetime = match is_reachable {
                Some(false) => FAILURE_LIFETIME,
                _ => REACH_LIFETIME,
            };
            if time.elapsed() < lifetime {
                return is_reachable;
            }
        }
        let is_reachable = try_address(overview).await;
        *reach = Some((Instant::now(), is_reachable));
        is_reachable
    }
}

/// A node on the line. It is dropped early only if the node hangs up.
struct Call<'a>(&'a Node);

impl Drop for Call<'_> {
    fn drop(&mut self) {
        self.0.hang_up();
    }
}

impl Queue {
    /// Leaves out what nobody waits for any more.
    fn take(&mut self) -> Vec<Request> {
        self.waiting.retain(|_, sender| !sender.is_closed());
        let mut taken = Vec::new();
        let mut size = 0;
        while let Some(request) = self.requests.front() {
            size += request
                .body
                .as_ref()
                .map_or(0, |body| body.to_string().len());
            if size > MAX_BATCH && !taken.is_empty() {
                break;
            }
            let request = self.requests.pop_front().expect("there is one");
            if self.waiting.contains_key(&request.id) {
                taken.push(request);
            }
        }
        taken
    }
}

/// Only public addresses: a server must not make the panel look around in the
/// network of its own machine.
async fn try_address(overview: &Value) -> Option<bool> {
    let addresses = overview["addresses"].as_array()?;
    let door = addresses
        .iter()
        .find(|address| address["purpose"] == "sign_in" && address["transport"] == "TCP")?;
    let host = door["host"].as_str()?.to_owned();
    let port = u16::try_from(door["port"].as_u64()?).ok()?;
    let found = match host.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => tokio::net::lookup_host((host, port)).await.ok()?.collect(),
    };
    let address = found.into_iter().find(|address| is_public(address.ip()))?;
    let connected = timeout(Duration::from_secs(4), TcpStream::connect(address)).await;
    Some(matches!(connected, Ok(Ok(_))))
}

#[derive(Deserialize)]
struct Proof {
    nonce: String,
    network: String,
    records: Vec<String>,
    signature: String,
}

#[derive(Deserialize)]
struct Answers {
    answers: Vec<Answer>,
}

type Shared = State<Arc<Panel>>;
type Reply = Result<Json<Value>, StatusCode>;

pub fn router() -> Router<Arc<Panel>> {
    Router::new()
        .route("/crustline/v1/panel/begin", post(begin))
        .route("/crustline/v1/panel/open", post(open))
        .route("/crustline/v1/panel/poll", post(poll))
        .route("/crustline/v1/panel/leave", post(leave))
        .route("/crustline/v1/panel/link", post(link))
        .layer(DefaultBodyLimit::max(MAX_MESSAGE))
}

async fn begin(
    State(panel): Shared,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Json<Value> {
    let nonce = hex::encode(panel.nodes.nonce());
    Json(json!({ "nonce": nonce, "address": caller(peer.ip(), &headers, panel.is_behind_proxy) }))
}

/// The installer needs the public address of a machine that does not know it.
/// A proxy on this machine or of the hosting says for whom it asks, and nobody
/// else is believed.
/// Nothing is decided by this address, so a wrong one harms only who sent it.
fn caller(peer: IpAddr, headers: &HeaderMap, is_behind_proxy: bool) -> IpAddr {
    let peer = peer.to_canonical();
    if !peer.is_loopback() && !is_behind_proxy {
        return peer;
    }
    let named = headers.get_all("x-forwarded-for").iter().next_back();
    let named =
        named.and_then(|value| value.to_str().ok()?.rsplit(',').next()?.trim().parse().ok());
    named.map_or(peer, |address: IpAddr| address.to_canonical())
}

fn bytes<const N: usize>(text: &str) -> Result<[u8; N], StatusCode> {
    let mut bytes = [0; N];
    hex::decode_to_slice(text, &mut bytes).map_err(|_| StatusCode::BAD_REQUEST)?;
    Ok(bytes)
}

async fn open(State(panel): Shared, Json(proof): Json<Proof>) -> Reply {
    let nonce = bytes(&proof.nonce)?;
    if !panel.nodes.take_nonce(&nonce) || bytes(&proof.network)? != panel.network.0 {
        return Err(StatusCode::FORBIDDEN);
    }
    let records: Result<Vec<_>, _> = proof.records.iter().map(hex::decode).collect();
    let records = records.map_err(|_| StatusCode::BAD_REQUEST)?;
    let (server, key) =
        current_key(panel.network, &records, now()).map_err(|_| StatusCode::FORBIDDEN)?;
    let opening = Opening {
        network: Network(panel.network.0),
        server,
        nonce,
        panel: panel.origin.clone(),
    };
    if !opening.is_signed_by(&key, &bytes(&proof.signature)?) {
        return Err(StatusCode::FORBIDDEN);
    }
    let session = panel.nodes.open(server.0);
    let told = panel.clone();
    tokio::spawn(async move { told.pass_on_bans(&server.0).await });
    Ok(Json(json!({ "session": session })))
}

async fn poll(State(panel): Shared, headers: HeaderMap, Json(body): Json<Answers>) -> Reply {
    let (server, node) = panel.nodes.by_session(&headers)?;
    node.take_answers(body.answers);
    if let Err(error) = panel.store().saw(&server, now()) {
        eprintln!("a server is not noted: {error:#}");
    }
    let requests = node.requests().await?;
    Ok(Json(json!({ "requests": requests })))
}

async fn leave(State(panel): Shared, headers: HeaderMap, Json(body): Json<Answers>) -> Reply {
    let (_, node) = panel.nodes.by_session(&headers)?;
    node.take_answers(body.answers);
    node.hang_up();
    Ok(Json(json!({})))
}

/// Whoever can run programs on the machine of the server owns it here.
async fn link(State(panel): Shared, headers: HeaderMap) -> Reply {
    let (server, _) = panel.nodes.by_session(&headers)?;
    let made = panel.store().add_server(&server, now());
    let made = made.and_then(|()| panel.make_link(&server, Role::Owner, LINK_LIFETIME));
    let link = made.map_err(|error| {
        eprintln!("no link for a server: {error:#}");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    Ok(Json(json!({ "link": link })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_known_proxy_is_believed() {
        let mut headers = HeaderMap::new();
        let here = "127.0.0.1".parse().unwrap();
        let there = "9.9.9.9".parse().unwrap();
        assert_eq!(caller(here, &headers, false), here);
        headers.insert("x-forwarded-for", "1.2.3.4, 8.8.8.8".parse().unwrap());
        assert_eq!(caller(here, &headers, false).to_string(), "8.8.8.8");
        assert_eq!(caller(there, &headers, false), there);
        assert_eq!(caller(there, &headers, true).to_string(), "8.8.8.8");
    }
}
