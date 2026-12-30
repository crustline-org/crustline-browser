//! The side of the servers, with a stand-in for a node.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, StatusCode};
use crustline_core::phrase::Entropy;
use crustline_core::record::Network;
use crustline_core::remote_panel::Opening;
use crustline_net::identity::LocalIdentity;
use crustline_net::system_clock;
use opentrack_panel::store::Store;
use opentrack_panel::{Panel, router};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

const NET: Network = Network(*b"paneltst");
const ORIGIN: &str = "https://panel.example";
const CALLER: SocketAddr = SocketAddr::new(
    std::net::IpAddr::V4(std::net::Ipv4Addr::new(9, 9, 9, 9)),
    40000,
);

struct Stand {
    router: Router,
    identity: LocalIdentity,
    _dir: TempDir,
}

fn stand() -> Stand {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("server.identity");
    let identity = LocalIdentity::create(&path, NET, &Entropy::new([1; 32]), system_clock());
    let panel = Panel::new(ORIGIN, NET, Store::in_memory().unwrap()).unwrap();
    Stand {
        router: router(Arc::new(panel)).layer(MockConnectInfo(CALLER)),
        identity: identity.unwrap(),
        _dir: dir,
    }
}

impl Stand {
    async fn call(&self, request: Request<Body>) -> (StatusCode, Value) {
        let answer = self.router.clone().oneshot(request).await.unwrap();
        let status = answer.status();
        let bytes = axum::body::to_bytes(answer.into_body(), 1 << 20).await;
        let body = serde_json::from_slice(&bytes.unwrap()).unwrap_or_default();
        (status, body)
    }

    async fn post(&self, path: &str, session: &str, body: Value) -> (StatusCode, Value) {
        let request = Request::post(format!("/crustline/v1/panel/{path}"))
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {session}"))
            .body(Body::from(body.to_string()));
        self.call(request.unwrap()).await
    }

    async fn nonce(&self) -> [u8; 32] {
        let (_, body) = self.post("begin", "", json!({})).await;
        let mut nonce = [0; 32];
        hex::decode_to_slice(body["nonce"].as_str().unwrap(), &mut nonce).unwrap();
        nonce
    }

    fn proof(&self, nonce: [u8; 32], panel: &str) -> Value {
        let opening = Opening {
            network: NET,
            server: self.identity.id(),
            nonce,
            panel: panel.into(),
        };
        let records = self
            .identity
            .records()
            .map(|record| hex::encode(record.wire()));
        json!({
            "nonce": hex::encode(nonce),
            "network": hex::encode(NET.0),
            "records": records,
            "signature": hex::encode(opening.sign(self.identity.key())),
            "version": "0.0.0",
        })
    }

    async fn open(&self) -> String {
        let proof = self.proof(self.nonce().await, ORIGIN);
        let (status, body) = self.post("open", "", proof).await;
        assert_eq!(status, StatusCode::OK);
        body["session"].as_str().unwrap().to_owned()
    }
}

#[tokio::test]
async fn a_node_proves_who_it_is() {
    let stand = stand();
    let nonce = stand.nonce().await;
    let proof = stand.proof(nonce, ORIGIN);
    assert_eq!(
        stand.post("open", "", proof.clone()).await.0,
        StatusCode::OK
    );
    let again = stand.post("open", "", proof).await;
    assert_eq!(again.0, StatusCode::FORBIDDEN, "each number is good once");

    let elsewhere = stand.proof(stand.nonce().await, "https://other.example");
    let passed_on = stand.post("open", "", elsewhere).await;
    assert_eq!(passed_on.0, StatusCode::FORBIDDEN);

    let made_up = stand.post("open", "", stand.proof([7; 32], ORIGIN)).await;
    assert_eq!(made_up.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_new_session_ends_the_earlier_one() {
    let stand = stand();
    let first = stand.open().await;
    let waiting = stand.post("poll", &first, json!({ "answers": [] }));
    let (ended, second) = tokio::join!(waiting, async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        stand.open().await
    });
    assert_eq!(ended.0, StatusCode::UNAUTHORIZED);
    let unknown = stand.post("link", &first, json!({})).await;
    assert_eq!(unknown.0, StatusCode::UNAUTHORIZED);
    assert_eq!(
        stand.post("link", &second, json!({})).await.0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn a_link_names_the_server_until_it_is_used() {
    let stand = stand();
    let session = stand.open().await;
    let (_, body) = stand.post("link", &session, json!({})).await;
    let link = body["link"].as_str().unwrap();
    let code = link.strip_prefix("https://panel.example/").unwrap();

    // Looking at it asks the node for the name.
    let look = Request::get(format!("/api/links/{code}")).body(Body::empty());
    let node = async {
        let poll = stand.post("poll", &session, json!({ "answers": [] })).await;
        let request = &poll.1["requests"][0];
        assert_eq!(request["path"], "/api/overview");
        let answer =
            json!({ "id": request["id"], "status": 200, "body": { "name": "Night City" } });
        stand
            .post("leave", &session, json!({ "answers": [answer] }))
            .await
    };
    let (looked, _) = tokio::join!(stand.call(look.unwrap()), node);
    assert_eq!(looked.1, json!({ "name": "Night City", "role": "owner" }));

    let page = Request::get(format!("/{code}")).body(Body::empty());
    assert_eq!(stand.call(page.unwrap()).await.0, StatusCode::OK);
    let unknown = Request::get("/api/links/AAAA-BBBB-CCCC").body(Body::empty());
    assert_eq!(stand.call(unknown.unwrap()).await.0, StatusCode::GONE);
}

#[tokio::test]
async fn strangers_see_and_change_nothing() {
    let stand = stand();
    stand.open().await;
    let server = hex::encode(stand.identity.id().0);
    for path in ["", "/players", "/bans", "/card", "/updates", "/members"] {
        let request = Request::get(format!("/api/servers/{server}{path}"));
        let answer = stand.call(request.body(Body::empty()).unwrap()).await;
        assert_eq!(answer.0, StatusCode::UNAUTHORIZED, "{path}");
    }
    // What a page of another site could send.
    let request = Request::post("/api/sign-in/begin").body(Body::empty());
    assert_eq!(stand.call(request.unwrap()).await.0, StatusCode::FORBIDDEN);
    let request = Request::post("/api/register/begin")
        .header("x-panel", "1")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"code":"AAAA-BBBB-CCCC"}"#));
    assert_eq!(stand.call(request.unwrap()).await.0, StatusCode::GONE);
}

#[tokio::test]
async fn the_installer_learns_its_address() {
    let (_, body) = stand().post("begin", "", json!({})).await;
    assert_eq!(body["address"], "9.9.9.9");
}

struct Page {
    cookie: String,
    code: String,
}

impl Stand {
    async fn page(&self) -> Page {
        let request = Request::post("/api/add")
            .header("x-panel", "1")
            .header("content-type", "application/json")
            .body(Body::from("{}"));
        let answer = self.router.clone().oneshot(request.unwrap()).await.unwrap();
        let cookie = answer.headers()["set-cookie"].to_str().unwrap();
        let cookie = cookie.split(';').next().unwrap().to_owned();
        let bytes = axum::body::to_bytes(answer.into_body(), 1 << 20).await;
        let body: Value = serde_json::from_slice(&bytes.unwrap()).unwrap();
        let code = body["code"].as_str().unwrap().to_owned();
        Page { cookie, code }
    }

    async fn look(&self, cookie: &str) -> (StatusCode, Value) {
        let request = Request::get("/api/add").header("cookie", cookie);
        self.call(request.body(Body::empty()).unwrap()).await
    }

    async fn say(&self, cookie: &str, body: Value) -> StatusCode {
        let request = Request::post("/api/add/answer")
            .header("cookie", cookie)
            .header("x-panel", "1")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()));
        self.call(request.unwrap()).await.0
    }
}

fn report(code: &str, step: &str, question: Option<u64>, link: Option<&str>) -> Value {
    let server = json!({
        "name": "Night City", "directory": "/srv/game", "port": 30120, "max_players": 64,
        "link": link,
    });
    json!({
        "code": code, "run": "one", "step": step, "servers": [server], "question": question,
        "restart_at": null, "error": null,
    })
}

#[tokio::test]
async fn the_page_answers_the_installer() {
    let stand = stand();
    let page = stand.page().await;
    let (_, unknown) = stand
        .post("setup", "", report("AAAA-AAAA", "searching", None, None))
        .await;
    assert_eq!(unknown["is_known"], false);

    let asks = report(&page.code, "restart", Some(1), None);
    let browser = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let (_, shown) = stand.look(&page.cookie).await;
        assert_eq!(shown["runs"][0]["step"], "restart");
        assert_eq!(shown["runs"][0]["question"], 1);
        let answer = |question| json!({ "run": "one", "question": question, "answer": "now" });
        // The code is in a command that others may see. It is not enough.
        let stranger = stand.page().await;
        let refused = stand.say(&stranger.cookie, answer(1)).await;
        assert_eq!(refused, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(stand.say("", answer(1)).await, StatusCode::NOT_FOUND);
        let early = stand.say(&page.cookie, answer(2)).await;
        assert_eq!(early, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(stand.say(&page.cookie, answer(1)).await, StatusCode::OK);
        stand.look(&page.cookie).await.1
    };
    let ((_, answered), shown) = tokio::join!(stand.post("setup", "", asks), browser);
    assert_eq!(answered, json!({ "is_known": true, "answer": "now" }));
    assert_eq!(shown["runs"][0]["question"], Value::Null);
}

#[tokio::test]
async fn a_server_comes_to_the_page_with_its_link() {
    let stand = stand();
    let page = stand.page().await;
    let session = stand.open().await;
    let (_, body) = stand.post("link", &session, json!({})).await;
    let link = body["link"].as_str().unwrap().to_owned();
    stand
        .post("leave", &session, json!({ "answers": [] }))
        .await;
    for _ in 0..2 {
        let done = report(&page.code, "done", None, Some(&link));
        assert_eq!(stand.post("setup", "", done).await.0, StatusCode::OK);
    }
    let look = Request::get(link.replace(ORIGIN, "/api/links")).body(Body::empty());
    let used = stand.call(look.unwrap()).await;
    assert_eq!(used.0, StatusCode::GONE, "nobody else can use the link");
    assert_eq!(stand.look("").await.0, StatusCode::NOT_FOUND);
    // It hung up, so the page has to give up on it soon.
    let (_, shown) = stand.look(&page.cookie).await;
    let id = hex::encode(stand.identity.id().0);
    assert_eq!(shown["servers"][0]["id"], id);
    assert!(!shown.to_string().contains(link.rsplit('/').next().unwrap()));
}
