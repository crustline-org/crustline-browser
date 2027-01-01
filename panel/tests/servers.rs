//! What the site shows of the servers.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use crustline_core::announcement::{About, Announcement, Endpoint, Kind, Purpose, Transport};
use crustline_core::picture::PictureHash;
use crustline_core::record::Network;
use opentrack_approved::{Card, Hash, List, Server, outside};
use opentrack_panel::servers::{Hubs, shown};
use opentrack_panel::store::Store;
use opentrack_panel::{Panel, router};
use tower::ServiceExt;

const GAME: &str = "app.fastermp";

fn said(name: &str, game: &str, port: u16) -> Announcement {
    Announcement {
        name: name.into(),
        game: game.into(),
        endpoints: vec![Endpoint {
            kind: Kind::Direct,
            purpose: Purpose::Game,
            transport: Transport::Udp,
            host: "192.0.2.1".into(),
            port,
            priority: 0,
        }],
        players: 5,
        max_players: 9,
        queue: 0,
        compat: None,
        about: About {
            languages: vec!["ru".into()],
            mode: Some("Rude".into()),
            picture: Some(PictureHash([6; 32])),
            ..About::default()
        },
        project: None,
        has_join_screen: false,
    }
}

fn other(name: &str, port: u16, players: u64) -> outside::Server {
    outside::Server {
        game: GAME.into(),
        address: format!("192.0.2.1:{port}"),
        fingerprint: None,
        name: name.into(),
        players,
        max_players: 100,
    }
}

/// Has looked at server 1, and refuses server 4 and one without a node.
fn list() -> List {
    let card = Card {
        game: GAME.into(),
        name: Some("Quiet".into()),
        mode: Some("Roleplay".into()),
        picture: Some(Hash([7; 32])),
        ..Card::default()
    };
    List {
        version: 1,
        servers: vec![Server {
            id: [1; 32],
            name: "Quiet".into(),
            cards: Some(vec![card]),
        }],
        pictures: vec!["https://cdn.example.org/pictures/".parse().unwrap()],
        is_open: true,
        refused: vec![[4; 32], other("", 9, 1).id()],
    }
}

#[test]
fn the_site_shows_what_the_launcher_shows() {
    let connected = [
        ([1; 32], said("Loud", GAME, 1)),
        ([2; 32], said("New\u{202e}  one", GAME, 2)),
        ([3; 32], said("quiet!", GAME, 3)),
        ([4; 32], said("Refused", GAME, 4)),
        ([5; 32], said("Foreign", "org.example.game", 5)),
    ];
    let others = [
        other("Small", 7, 1),
        other("Large", 8, 50),
        other("Refused", 9, 9),
        // The approved server takes its place, and the new one does not.
        other("Twin of 1", 1, 9),
        other("Twin of 2", 2, 9),
    ];
    let servers = shown(&list(), &connected, &others);
    let names: Vec<_> = servers.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(names, ["Quiet", "New one", "Large", "Twin of 2", "Small"]);

    let [first, new, large, ..] = &servers[..] else {
        panic!("servers are missing");
    };
    let picture = format!("https://cdn.example.org/pictures/{}", "07".repeat(32));
    assert_eq!(first.image.as_ref(), Some(&picture));
    assert_eq!(
        (&first.modes[..], first.platform),
        (&["Roleplay".into()][..], "FasterMP")
    );
    // Nobody has looked at its picture.
    assert_eq!(
        (&new.image, &new.languages[..]),
        (&None, &["ru".into()][..])
    );
    assert!(large.is_outside && !new.is_outside);
    let link = format!("opentrack://server/{}", hex::encode(others[1].id()));
    assert_eq!(large.connect_url, link);
    // Players join through the launcher.
    assert!(
        !serde_json::to_string(&servers)
            .unwrap()
            .contains("192.0.2.1")
    );
}

#[tokio::test]
async fn without_a_signed_list_nothing_is_shown() {
    let store = Store::open(":memory:".as_ref()).unwrap();
    let panel = Panel::new("http://localhost:8090", Network([1; 8]), store).unwrap();
    let panel = Arc::new(panel);
    let mut hubs = Hubs::new(Vec::new(), Network([1; 8]), Vec::new());
    assert!(!hubs.round(&panel).await);
    let request = Request::get("/servers.json").body(Body::empty()).unwrap();
    let answer = router(panel).oneshot(request).await.unwrap();
    assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(answer.headers()["access-control-allow-origin"], "*");
}
