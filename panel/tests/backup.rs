use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use crustline_core::record::Network;
use opentrack_panel::Panel;
use opentrack_panel::backup::Backups;
use opentrack_panel::store::Store;

type Files = Arc<Mutex<HashMap<String, Bytes>>>;

/// A storage that wants a key, as Bunny Storage does.
async fn storage() -> (String, Files) {
    let files = Files::default();
    let read = async |State(files): State<Files>, Path(name): Path<String>, headers: HeaderMap| {
        if headers.get("AccessKey").is_none_or(|key| key != "secret") {
            return Err(StatusCode::UNAUTHORIZED);
        }
        let files = files.lock().unwrap();
        files.get(&name).cloned().ok_or(StatusCode::NOT_FOUND)
    };
    let write = async |State(files): State<Files>, Path(name): Path<String>, body: Bytes| {
        files.lock().unwrap().insert(name, body);
        StatusCode::CREATED
    };
    let app = Router::new().route("/zone/{name}", get(read).put(write));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let folder = format!("http://{}/zone", listener.local_addr().unwrap());
    let app = app.with_state(files.clone());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (folder, files)
}

#[tokio::test]
async fn a_lost_database_comes_back() {
    let (folder, files) = storage().await;
    let backups = Backups::new(&folder, "secret").unwrap();
    let home = tempfile::tempdir().unwrap();
    let first = home.path().join("first.db");
    assert!(!backups.restore(&first).await.unwrap(), "nothing yet");

    let store = Store::open(&first).unwrap();
    store.add_page(&[7; 32], "K7M4-Q2XP", 9).unwrap();
    let panel = Panel::new("https://panel.example", Network([0; 8]), store).unwrap();
    backups.save(&panel, &first).await.unwrap();
    backups.save(&panel, &first).await.unwrap();
    assert_eq!(files.lock().unwrap().len(), 2, "the last one and the day");
    assert!(!backups.restore(&first).await.unwrap(), "it is still there");

    let second = home.path().join("second.db");
    assert!(backups.restore(&second).await.unwrap());
    let store = Store::open(&second).unwrap();
    assert!(store.page_with_code("K7M4-Q2XP", 1).unwrap().is_some());
}

#[tokio::test]
async fn the_panel_does_not_start_empty_by_mistake() {
    let (folder, files) = storage().await;
    let home = tempfile::tempdir().unwrap();
    let database = home.path().join("panel.db");
    let stranger = Backups::new(&folder, "wrong").unwrap();
    assert!(stranger.restore(&database).await.is_err());

    let damaged = Bytes::from_static(b"not a database");
    files
        .lock()
        .unwrap()
        .insert("latest.db".to_owned(), damaged);
    let backups = Backups::new(&folder, "secret").unwrap();
    assert!(backups.restore(&database).await.is_err());
    assert!(!database.exists());
}
