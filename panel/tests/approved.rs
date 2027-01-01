//! Where the panel gets the signed list of servers.

use axum::Router;
use axum::routing::get;
use crustline_approved::{Key, PURPOSE};
use crustline_core::record::Network;
use opentrack_panel::approved::Places;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use serde_json::json;
use tokio::net::TcpListener;

fn signer(seed: u8) -> SigningKey {
    SigningKey::from_slice(&[seed; 32]).unwrap()
}

fn key(seed: u8) -> Key {
    let point = signer(seed).verifying_key().to_encoded_point(true);
    hex::encode(point).parse().unwrap()
}

fn list(seed: u8, version: u64) -> String {
    let text = json!({ "network": "0101010101010101", "version": version, "servers": [] });
    let text = text.to_string();
    let signature: Signature = signer(seed).sign(&[PURPOSE, text.as_bytes()].concat());
    json!({ "signed": text, "signature": hex::encode(signature.to_der()) }).to_string()
}

async fn places(paths: &[&str]) -> Places {
    let old = list(1, 5);
    let new = list(1, 6);
    let foreign = list(2, 9);
    let app = Router::new()
        .route("/old", get(async || old))
        .route("/new", get(async || new))
        .route("/foreign", get(async || foreign));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    let files = paths.iter().map(|path| format!("http://{address}/{path}"));
    Places::new(files.collect(), Vec::new(), vec![key(1)], Network([1; 8]))
}

#[tokio::test]
async fn the_newest_list_of_the_owner_wins() {
    let places = places(&["missing", "new", "foreign", "old"]).await;
    assert_eq!(places.newest().await.unwrap().version, 6);
}

#[tokio::test]
async fn without_a_valid_list_nothing_is_known() {
    assert!(
        places(&["missing", "foreign"])
            .await
            .newest()
            .await
            .is_err()
    );
}
