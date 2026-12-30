//! What the signed list of the launcher says about servers.
//!
//! The panel only tells owners about it, so the signature is left to the
//! launcher. In an *open* list every server is shown at once and only pictures
//! wait for a check. In one without that word, a server waits too.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::store::ServerId;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Signed {
    open: bool,
    /// The servers that nobody sees.
    refused: HashSet<String>,
    /// SHA-256 of pictures that nobody sees.
    rejected: HashSet<String>,
    servers: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    #[serde(default)]
    cards: Option<Vec<Card>>,
}

/// One for each game in which the server was seen.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Card {
    picture: Option<String>,
    project: Option<Project>,
    /// What OpenTrack has put in place of the words of the server.
    edited: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Project {
    picture: Option<String>,
}

#[derive(Default)]
pub struct Listing {
    pub is_open: bool,
    refused: HashSet<String>,
    rejected: HashSet<String>,
    servers: HashMap<String, Vec<Card>>,
}

impl Listing {
    pub fn read(file: &str) -> Result<Self> {
        #[derive(Deserialize)]
        struct File {
            signed: String,
        }
        let File { signed } = serde_json::from_str(file)?;
        let signed: Signed = serde_json::from_str(&signed)?;
        let servers = signed.servers.into_iter();
        Ok(Self {
            is_open: signed.open,
            refused: signed.refused,
            rejected: signed.rejected,
            servers: servers
                .map(|entry| (entry.id, entry.cards.unwrap_or_default()))
                .collect(),
        })
    }

    pub fn is_refused(&self, server: &ServerId) -> bool {
        self.refused.contains(&hex::encode(server))
    }

    /// Whether players see the server as soon as it is on.
    pub fn is_approved(&self, server: &ServerId) -> bool {
        !self.is_refused(server)
            && (self.is_open || self.servers.contains_key(&hex::encode(server)))
    }

    /// What happens to the pictures of a card, as the page wants to know it.
    pub fn pictures(&self, server: &ServerId, card: &Value) -> Value {
        let cards = self.servers.get(&hex::encode(server));
        let cards = cards.map(Vec::as_slice).unwrap_or_default();
        let state = |picture: &Value, part: &str, shown: Vec<&Option<String>>| {
            let picture = picture.as_str().filter(|picture| !picture.is_empty())?;
            let hash = hex::encode(Sha256::digest(STANDARD.decode(picture).ok()?));
            let mut edited = cards.iter().flat_map(|card| &card.edited);
            Some(if self.rejected.contains(&hash) {
                "rejected"
            } else if edited.any(|name| name == part)
                || shown.iter().any(|shown| shown.as_ref() == Some(&hash))
            {
                "shown"
            } else {
                "waiting"
            })
        };
        let own = cards.iter().map(|card| &card.picture).collect();
        let projects = cards.iter().filter_map(|card| card.project.as_ref());
        let of_project = projects.map(|project| &project.picture).collect();
        json!({
            "own": state(&card["picture"], "picture", own),
            "project": state(&card["project"]["picture"], "project.picture", of_project),
        })
    }
}
