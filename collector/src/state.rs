//! What the collector remembers between two rounds: since when each server
//! has been online, and how many players there were during the last day.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::history::History;
use crate::output::{self, Server};

pub const DAY_MS: u64 = 24 * 60 * 60_000;
/// The chart has one point for each half hour.
const SLOT_MS: u64 = 30 * 60_000;
const SLOTS: u64 = DAY_MS / SLOT_MS;

#[derive(Default, Serialize, Deserialize)]
pub struct State {
    servers: BTreeMap<String, Seen>,
    /// The highest number of players in each half hour, by its number since 1970.
    slots: BTreeMap<u64, u64>,
    /// The day in UTC, counted since 1970, and its highest number of players.
    peak: (u64, u64),
    /// Absent from files that an older collector wrote.
    #[serde(default)]
    pub charts: History,
}

/// Times are in Unix milliseconds.
#[derive(Serialize, Deserialize)]
struct Seen {
    online_since: u64,
    last_seen: u64,
}

impl State {
    /// A missing file is a first start.
    pub fn read(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                serde_json::from_str(&text).with_context(|| format!("in {}", path.display()))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
        }
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        output::write(path, self)
    }

    /// Records one round. A server that was missing for longer than `grace`
    /// starts its uptime again, and so does one whose clock ran backwards.
    pub fn observe(&mut self, servers: &[Server], now: u64, grace: u64) {
        for server in servers {
            let seen = self.servers.entry(server.id.clone()).or_insert(Seen {
                online_since: now,
                last_seen: now,
            });
            if now.saturating_sub(seen.last_seen) > grace || seen.online_since > now {
                seen.online_since = now;
            }
            seen.last_seen = now;
        }
        // A server that stays away is forgotten. Its uptime is gone anyway.
        self.servers
            .retain(|_, seen| now.saturating_sub(seen.last_seen) <= grace);

        let players: u64 = servers.iter().map(|server| server.players).sum();
        let slot = self.slots.entry(now / SLOT_MS).or_default();
        *slot = (*slot).max(players);
        let oldest = (now / SLOT_MS).saturating_sub(SLOTS - 1);
        self.slots.retain(|slot, _| *slot >= oldest);

        let today = now / DAY_MS;
        if self.peak.0 != today {
            self.peak = (today, 0);
        }
        self.peak.1 = self.peak.1.max(players);
    }

    /// For how long a server has been online without a break, in milliseconds.
    pub fn online_for(&self, id: &str, now: u64) -> u64 {
        self.servers
            .get(id)
            .map_or(0, |seen| now.saturating_sub(seen.online_since))
    }

    pub fn peak_today(&self) -> u64 {
        self.peak.1
    }

    /// Players during the last day, oldest first. A half hour in which the
    /// collector did not run counts as zero.
    pub fn history(&self, now: u64) -> Vec<u64> {
        let newest = now / SLOT_MS;
        let oldest = newest.saturating_sub(SLOTS - 1);
        (oldest..=newest)
            .map(|slot| self.slots.get(&slot).copied().unwrap_or(0))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: u64 = 60_000;
    const GRACE: u64 = 20 * MINUTE;

    fn server(id: &str, players: u64) -> Server {
        Server {
            id: id.to_owned(),
            name: String::new(),
            tags: Vec::new(),
            game: String::new(),
            platform: String::new(),
            mode: String::new(),
            players,
            max_players: 100,
            uptime_days: 0,
            image: None,
            address: None,
            connect_url: None,
        }
    }

    #[test]
    fn uptime_survives_a_short_break_and_not_a_long_one() {
        let mut state = State::default();
        let start = 1000 * DAY_MS;
        state.observe(&[server("a", 1)], start, GRACE);
        // Missing for one round, which is shorter than the grace period.
        state.observe(&[], start + 5 * MINUTE, GRACE);
        state.observe(&[server("a", 1)], start + 10 * MINUTE, GRACE);
        assert_eq!(state.online_for("a", start + 3 * DAY_MS) / DAY_MS, 3);

        state.observe(&[], start + 3 * DAY_MS, GRACE);
        let back = start + 3 * DAY_MS + GRACE + MINUTE;
        state.observe(&[server("a", 1)], back, GRACE);
        assert_eq!(state.online_for("a", back + DAY_MS - 1) / DAY_MS, 0);
        assert_eq!(state.online_for("a", back + DAY_MS) / DAY_MS, 1);
    }

    #[test]
    fn the_file_of_an_older_collector_can_be_read() {
        let old = r#"{"servers":{},"slots":{"5":7},"peak":[1,7]}"#;
        let state: State = serde_json::from_str(old).unwrap();
        assert_eq!(state.peak_today(), 7);
        assert_eq!(state.slots[&5], 7);
    }

    #[test]
    fn an_unknown_server_has_no_uptime() {
        assert_eq!(State::default().online_for("a", DAY_MS), 0);
    }

    #[test]
    fn history_covers_one_day_and_keeps_the_highest_value() {
        let mut state = State::default();
        let start = 1000 * DAY_MS;
        state.observe(&[server("a", 5)], start, GRACE);
        state.observe(&[server("a", 9), server("b", 2)], start + MINUTE, GRACE);
        state.observe(&[server("a", 3)], start + 2 * MINUTE, GRACE);
        let history = state.history(start + 2 * MINUTE);
        assert_eq!(history.len(), 48);
        assert_eq!(history.last(), Some(&11));
        assert_eq!(state.peak_today(), 11);

        // Two days later nothing of it is left.
        state.observe(&[server("a", 4)], start + 2 * DAY_MS, GRACE);
        let history = state.history(start + 2 * DAY_MS);
        assert_eq!(history.iter().sum::<u64>(), 4);
        assert_eq!(state.peak_today(), 4);
    }
}
