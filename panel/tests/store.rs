//! Who may manage which server, and what waits for a server.

use opentrack_panel::store::{Role, Store, Waiting};
use serde_json::json;

const SERVER: [u8; 32] = [1; 32];

fn waiting(player: &str, reason: Option<&str>) -> Waiting {
    Waiting {
        number: 0,
        player: player.into(),
        nickname: None,
        ban: reason.map(|reason| json!({ "reason": reason })),
    }
}

#[test]
fn links_expire() {
    let store = Store::in_memory().unwrap();
    store.add_server(&SERVER, 1).unwrap();
    store.add_link("code", &SERVER, Role::Full, 100).unwrap();
    assert_eq!(store.link("code", 99).unwrap(), Some((SERVER, Role::Full)));
    assert_eq!(store.link("code", 100).unwrap(), None);
    store.tidy(100).unwrap();
    assert_eq!(store.link("code", 99).unwrap(), None);
}

#[test]
fn the_last_decision_about_a_player_counts() {
    let store = Store::in_memory().unwrap();
    store.add_server(&SERVER, 1).unwrap();
    let first = store.wait(&SERVER, &waiting("a", Some("cheats"))).unwrap();
    store.wait(&SERVER, &waiting("b", Some("spam"))).unwrap();
    let last = store.wait(&SERVER, &waiting("a", None)).unwrap();
    assert_ne!(first, last);
    let left = store.waiting(&SERVER).unwrap();
    let players: Vec<_> = left.iter().map(|waiting| waiting.player.as_str()).collect();
    assert_eq!(players, ["b", "a"], "in the order they were made");
    assert!(left[1].ban.is_none());
    // The answer about the replaced one must not remove the new one.
    store.told(first).unwrap();
    assert_eq!(store.waiting(&SERVER).unwrap().len(), 2);
}

#[test]
fn a_server_that_leaves_takes_everything_along() {
    let store = Store::in_memory().unwrap();
    store.add_server(&SERVER, 1).unwrap();
    store.add_link("code", &SERVER, Role::Bans, 100).unwrap();
    store.wait(&SERVER, &waiting("a", None)).unwrap();
    store.remove_server(&SERVER).unwrap();
    assert_eq!(store.link("code", 1).unwrap(), None);
    assert!(store.waiting(&SERVER).unwrap().is_empty());
}
