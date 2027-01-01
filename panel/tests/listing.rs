//! What owners are told about the list of the launcher.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use opentrack_panel::listing::Listing;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const SERVER: [u8; 32] = [1; 32];
const OTHER: [u8; 32] = [2; 32];

fn listing(signed: &Value) -> Listing {
    serde_json::from_value(signed.clone()).unwrap()
}

fn hash(picture: &[u8]) -> String {
    hex::encode(Sha256::digest(picture))
}

#[test]
fn a_server_waits_unless_the_list_is_open() {
    let entry = json!([{ "id": hex::encode(SERVER), "name": "x" }]);
    let old = listing(&json!({ "servers": entry }));
    assert!(!old.is_open && old.is_approved(&SERVER) && !old.is_approved(&OTHER));
    let open = json!({ "open": true, "refused": [hex::encode(SERVER)], "servers": entry });
    let open = listing(&open);
    assert!(open.is_open && open.is_approved(&OTHER));
    assert!(open.is_refused(&SERVER) && !open.is_approved(&SERVER));
}

#[test]
fn every_picture_has_a_state_of_its_own() {
    let list = |cards: Value| {
        listing(&json!({
            "open": true,
            "rejected": [hash(b"bad")],
            "servers": [{ "id": hex::encode(SERVER), "cards": cards }],
        }))
    };
    let card = |own: &[u8], project: &[u8]| {
        json!({
            "picture": STANDARD.encode(own),
            "project": { "name": "x", "picture": STANDARD.encode(project) },
        })
    };
    let shown = list(json!([{ "picture": hash(b"own"), "project": { "picture": hash(b"all") } }]));
    let states = |listing: &Listing, card: Value| listing.pictures(&SERVER, &card);
    assert_eq!(
        states(&shown, card(b"own", b"all")),
        json!({ "own": "shown", "project": "shown" })
    );
    assert_eq!(
        states(&shown, card(b"new", b"bad")),
        json!({ "own": "waiting", "project": "rejected" })
    );
    assert_eq!(
        states(&shown, card(b"", b"")),
        json!({ "own": null, "project": null })
    );
    assert_eq!(
        shown.pictures(&OTHER, &card(b"own", b"all"))["own"],
        "waiting"
    );
    // A picture that OpenTrack has put there is what players see.
    let edited = list(json!([{ "picture": hash(b"ours"), "edited": ["picture"] }]));
    assert_eq!(
        states(&edited, card(b"own", b"all")),
        json!({ "own": "shown", "project": "waiting" })
    );
}

/// Made by `crust-release` with a test key.
#[test]
fn a_list_of_the_real_program_is_understood() {
    let file: Value = serde_json::from_str(include_str!("approved-open.json")).unwrap();
    let list: Listing = serde_json::from_str(file["signed"].as_str().unwrap()).unwrap();
    assert!(list.is_open && list.is_approved(&[0xbb; 32]) && list.is_approved(&OTHER));
    assert!(list.is_refused(&[0xdd; 32]) && !list.is_approved(&[0xdd; 32]));
    let picture = STANDARD.encode(b"own");
    let card = json!({ "picture": picture, "project": { "picture": picture } });
    let states = list.pictures(&[0xbb; 32], &card);
    assert_eq!(states, json!({ "own": "shown", "project": "waiting" }));
}
