//! Who is told when a Hub stops answering.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use crustline_core::record::Network;
use opentrack_panel::watch::Watch;
use tokio::net::TcpListener;

#[derive(Default)]
struct World {
    first_is_down: AtomicBool,
    second_is_down: AtomicBool,
    channel_is_down: AtomicBool,
    messages: Mutex<Vec<String>>,
}

async fn serve(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    address
}

fn status(is_down: &AtomicBool) -> StatusCode {
    match is_down.load(Relaxed) {
        true => StatusCode::BAD_GATEWAY,
        false => StatusCode::OK,
    }
}

async fn start() -> (Arc<World>, Watch) {
    let world = Arc::new(World::default());
    let info = "/crustline/v1/info";
    let first = async |State(world): State<Arc<World>>| status(&world.first_is_down);
    let second = async |State(world): State<Arc<World>>| status(&world.second_is_down);
    let take = async |State(world): State<Arc<World>>, body: String| {
        if world.channel_is_down.load(Relaxed) {
            return StatusCode::BAD_GATEWAY;
        }
        world.messages.lock().unwrap().push(body);
        StatusCode::NO_CONTENT
    };
    let first = serve(
        Router::new()
            .route(info, get(first))
            .with_state(world.clone()),
    )
    .await;
    let second = serve(
        Router::new()
            .route(info, get(second))
            .with_state(world.clone()),
    )
    .await;
    let channel = serve(
        Router::new()
            .route("/hook", post(take))
            .with_state(world.clone()),
    )
    .await;
    let hubs = [first, second].map(|hub| hub.parse().unwrap()).into();
    let watch = Watch::new(hubs, Network([1; 8]), format!("{channel}/hook")).unwrap();
    (world, watch)
}

async fn rounds(watch: &mut Watch, count: usize) {
    for _ in 0..count {
        watch.round().await;
    }
}

impl World {
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.messages.lock().unwrap())
    }
}

#[tokio::test]
async fn an_outage_is_told_once_and_so_is_its_end() {
    let (world, mut watch) = start().await;
    rounds(&mut watch, 4).await;
    assert!(world.take().is_empty(), "all is well");

    world.first_is_down.store(true, Relaxed);
    rounds(&mut watch, 2).await;
    assert!(world.take().is_empty(), "it may be a restart");
    rounds(&mut watch, 5).await;
    let told = world.take();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("не отвечает") && told[0].contains("1 из 2"));

    world.second_is_down.store(true, Relaxed);
    rounds(&mut watch, 3).await;
    let told = world.take();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("ни один хаб"));

    world.first_is_down.store(false, Relaxed);
    world.second_is_down.store(false, Relaxed);
    rounds(&mut watch, 3).await;
    let told = world.take();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].matches("снова отвечает").count(), 2);
}

#[tokio::test]
async fn a_message_that_did_not_arrive_is_sent_again() {
    let (world, mut watch) = start().await;
    world.first_is_down.store(true, Relaxed);
    world.channel_is_down.store(true, Relaxed);
    rounds(&mut watch, 4).await;
    assert!(world.take().is_empty());
    world.channel_is_down.store(false, Relaxed);
    rounds(&mut watch, 2).await;
    assert_eq!(world.take().len(), 1);
}

#[test]
fn the_channel_is_only_reached_encrypted() {
    let watch = Watch::new(
        Vec::new(),
        Network([1; 8]),
        "http://example.com/hook".into(),
    );
    assert!(watch.is_err());
}
