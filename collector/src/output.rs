//! The JSON file that the page reads. `README.md` describes its fields.

use std::path::Path;

use anyhow::{Context, Result};
use crustline_client::catalog::{Catalog, Server as Verified};
use crustline_core::announcement::{Endpoint, Purpose};
use serde::Serialize;

use crate::config::Config;
use crate::state::{DAY_MS, State};

#[derive(Serialize)]
pub struct Page {
    /// Unix time in milliseconds.
    pub updated_at: u64,
    pub peak_today: u64,
    pub history_24h: Vec<u64>,
    pub servers: Vec<Server>,
}

#[derive(Serialize)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub tags: Vec<String>,
    pub game: String,
    pub platform: String,
    pub mode: String,
    pub players: u64,
    pub max_players: u64,
    pub uptime_days: u64,
    pub image: Option<String>,
    pub address: Option<String>,
    pub connect_url: Option<String>,
}

/// Whether the configuration of this site lets the server be seen.
pub fn is_shown(config: &Config, server: &Verified) -> bool {
    let extra = config.servers.get(&hex::encode(server.id.0));
    config.games.contains_key(&server.announcement.game) && !extra.is_some_and(|extra| extra.hidden)
}

/// The servers of the catalog that this site shows, with the most players
/// first. The uptime is filled in by [`page`].
pub fn servers(config: &Config, catalog: &Catalog) -> Vec<Server> {
    let mut servers = Vec::new();
    for server in &catalog.servers {
        let Some(game) = config.games.get(&server.announcement.game) else {
            continue;
        };
        if !is_shown(config, server) {
            continue;
        }
        let id = hex::encode(server.id.0);
        let extra = config.servers.get(&id);
        let announcement = &server.announcement;
        servers.push(Server {
            // A server with two games is two rows.
            id: format!("{id}:{}", announcement.game),
            name: announcement.name.clone(),
            tags: extra.map(|extra| extra.tags.clone()).unwrap_or_default(),
            game: game.game.clone(),
            platform: game.platform.clone(),
            mode: extra
                .and_then(|extra| extra.mode.clone())
                .unwrap_or_else(|| game.mode.clone()),
            players: announcement.players,
            max_players: announcement.max_players,
            uptime_days: 0,
            image: extra.and_then(|extra| extra.image.clone()),
            address: game_address(&announcement.endpoints),
            connect_url: extra.and_then(|extra| extra.connect_url.clone()),
        });
    }
    servers.sort_by(|a, b| b.players.cmp(&a.players).then_with(|| a.id.cmp(&b.id)));
    servers
}

/// The address players connect to: the game endpoint that is tried first.
fn game_address(endpoints: &[Endpoint]) -> Option<String> {
    let endpoint = endpoints
        .iter()
        .filter(|endpoint| endpoint.purpose == Purpose::Game)
        .min_by_key(|endpoint| endpoint.priority)?;
    // An IPv6 address needs brackets to be told apart from the port.
    Some(if endpoint.host.contains(':') {
        format!("[{}]:{}", endpoint.host, endpoint.port)
    } else {
        format!("{}:{}", endpoint.host, endpoint.port)
    })
}

pub fn page(mut servers: Vec<Server>, state: &State, now: u64) -> Page {
    for server in &mut servers {
        server.uptime_days = state.online_for(&server.id, now) / DAY_MS;
    }
    Page {
        updated_at: now,
        peak_today: state.peak_today(),
        history_24h: state.history(now),
        servers,
    }
}

/// Replaces the file in one step, so nobody ever reads half of it.
pub fn write(path: &Path, content: &impl Serialize) -> Result<()> {
    let text = serde_json::to_string(content)?;
    let partial = path.with_extension("json.partial");
    std::fs::write(&partial, text).with_context(|| format!("writing {}", partial.display()))?;
    std::fs::rename(&partial, path).with_context(|| format!("writing {}", path.display()))
}
