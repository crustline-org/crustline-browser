//! How many players each game and each server had, for the charts of the
//! OpenTrack module. `README.md` describes the files.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use crustline_client::catalog::Catalog;
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::output;
use crate::state::DAY_MS;

const SLOT_MS: u64 = 30 * 60_000;
const DAY_SLOTS: u64 = DAY_MS / SLOT_MS;
const WEEK_SLOTS: u64 = 7 * DAY_SLOTS;
/// A point of the week covers two hours.
const WEEK_STEP: u64 = 4;
/// No game has more places than this. The module draws the same line, so that
/// a server cannot spoil the total with a number it made up.
const MAX_PLACES: u64 = 10_000;

/// Slots are half hours, by their number since 1970.
#[derive(Default, Serialize, Deserialize)]
pub struct History {
    /// How often the Hubs were read in each slot of the last week.
    rounds: BTreeMap<u64, u64>,
    /// By game identifier.
    games: BTreeMap<String, Game>,
}

/// The players of all rounds of a slot, added up. Divided by the rounds this is
/// the average, so the averages of several servers add up to that of a project.
type Sums = BTreeMap<u64, u64>;

#[derive(Default, Serialize, Deserialize)]
struct Game {
    total: Sums,
    /// By ServerID in hexadecimal, for the last day.
    servers: BTreeMap<String, Sums>,
}

/// The players of one server in one round.
pub struct Count {
    pub game: String,
    pub server: String,
    pub players: u64,
}

#[derive(Serialize)]
struct File<'a> {
    version: u32,
    game: &'a str,
    /// Times are in Unix milliseconds.
    updated_at: u64,
    day: Series,
    week: Series,
    /// The points of each server, at the same times as those of `day`.
    servers: BTreeMap<&'a str, Vec<Option<u64>>>,
}

/// Average numbers of players, oldest first. The last point is not over yet.
/// `None` where nothing was measured.
#[derive(Serialize)]
struct Series {
    /// When the first point begins.
    from: u64,
    step: u64,
    players: Vec<Option<u64>>,
}

/// The servers of the catalog that this site shows.
pub fn counts(config: &Config, catalog: &Catalog) -> Vec<Count> {
    let servers = catalog.servers.iter();
    servers
        .filter(|server| output::is_shown(config, server))
        .map(|server| {
            let said = &server.announcement;
            Count {
                game: said.game.clone(),
                server: hex::encode(server.id.0),
                players: said.players.min(said.max_players).min(MAX_PLACES),
            }
        })
        .collect()
}

impl History {
    pub fn observe(&mut self, counts: &[Count], now: u64) {
        let slot = now / SLOT_MS;
        *self.rounds.entry(slot).or_default() += 1;
        for count in counts {
            let game = self.games.entry(count.game.clone()).or_default();
            *game.total.entry(slot).or_default() += count.players;
            let server = game.servers.entry(count.server.clone()).or_default();
            *server.entry(slot).or_default() += count.players;
        }

        // Slots after this one come from a clock that was wrong.
        let week = first(slot, WEEK_SLOTS)..=slot;
        let day = first(slot, DAY_SLOTS)..=slot;
        self.rounds.retain(|slot, _| week.contains(slot));
        self.games.retain(|_, game| {
            game.total.retain(|slot, _| week.contains(slot));
            game.servers.retain(|_, sums| {
                sums.retain(|slot, _| day.contains(slot));
                !sums.is_empty()
            });
            !game.total.is_empty()
        });
    }

    /// Writes one file for each game that the site shows.
    pub fn write(&self, config: &Config, now: u64) -> Result<()> {
        let folder = &config.history;
        std::fs::create_dir_all(folder)
            .with_context(|| format!("creating {}", folder.display()))?;
        for game in config.games.keys() {
            let path = folder.join(format!("{game}.json"));
            output::write(&path, &self.file(game, now))?;
        }
        Ok(())
    }

    fn file<'a>(&'a self, name: &'a str, now: u64) -> File<'a> {
        let slot = now / SLOT_MS;
        let day = first(slot, DAY_SLOTS);
        // Points of the week begin at even hours, or they would change their
        // values each time the week moves on.
        let week = (slot / WEEK_STEP * WEEK_STEP).saturating_sub(WEEK_SLOTS - WEEK_STEP);
        let none = Sums::new();
        let game = self.games.get(name);
        let total = game.map_or(&none, |game| &game.total);
        let servers = game.into_iter().flat_map(|game| &game.servers);
        let servers = servers.map(|(id, sums)| {
            // Nothing is known about a server before it was first seen.
            let seen = sums.keys().next().copied().unwrap_or(slot);
            (id.as_str(), self.averages(sums, day, 1, slot, seen))
        });
        File {
            version: 1,
            game: name,
            updated_at: now,
            day: Series {
                from: day * SLOT_MS,
                step: SLOT_MS,
                players: self.averages(total, day, 1, slot, day),
            },
            week: Series {
                from: week * SLOT_MS,
                step: WEEK_STEP * SLOT_MS,
                players: self.averages(total, week, WEEK_STEP, slot, week),
            },
            servers: servers.collect(),
        }
    }

    /// One point for each `step` slots from `from` to `last`. Slots before
    /// `known` count as not measured.
    fn averages(
        &self,
        sums: &Sums,
        from: u64,
        step: u64,
        last: u64,
        known: u64,
    ) -> Vec<Option<u64>> {
        let mut points = Vec::new();
        let mut start = from;
        while start <= last {
            let slots = start.max(known)..start + step;
            let mut rounds = 0;
            let mut players = 0;
            for slot in slots {
                rounds += self.rounds.get(&slot).copied().unwrap_or(0);
                players += sums.get(&slot).copied().unwrap_or(0);
            }
            points.push((rounds > 0).then(|| (players + rounds / 2) / rounds));
            start += step;
        }
        points
    }
}

/// The first of `count` slots that end with `last`.
fn first(last: u64, count: u64) -> u64 {
    last.saturating_sub(count - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 1000 * DAY_MS;
    const MINUTE: u64 = 60_000;

    fn count(server: &str, players: u64) -> Count {
        Count {
            game: "game".into(),
            server: server.into(),
            players,
        }
    }

    #[test]
    fn averages_of_servers_add_up_to_the_total() {
        let mut history = History::default();
        history.observe(&[count("a", 10), count("b", 4)], START);
        // `b` is gone in the second round, so it had 2 on average.
        history.observe(&[count("a", 20)], START + MINUTE);
        let file = history.file("game", START + MINUTE);
        assert_eq!(file.day.players.len(), 48);
        assert_eq!(file.day.players[47], Some(17));
        assert_eq!(file.servers["a"][47], Some(15));
        assert_eq!(file.servers["b"][47], Some(2));
        assert_eq!(file.week.players.len(), 84);
        assert_eq!(file.week.players[83], Some(17));
    }

    #[test]
    fn a_gap_is_not_the_same_as_no_players() {
        let mut history = History::default();
        history.observe(&[count("a", 6)], START);
        // The collector does not run for half an hour, then `a` is gone and
        // `b` is new.
        history.observe(&[], START + 2 * SLOT_MS);
        history.observe(&[count("b", 8)], START + 3 * SLOT_MS);
        let file = history.file("game", START + 3 * SLOT_MS);
        assert_eq!(file.day.players[43], None);
        assert_eq!(file.day.players[44..], [Some(6), None, Some(0), Some(8)]);
        assert_eq!(file.servers["a"][44..], [Some(6), None, Some(0), Some(0)]);
        assert_eq!(file.servers["b"][44..], [None, None, None, Some(8)]);
    }

    #[test]
    fn times_name_the_beginning_of_each_point() {
        let mut history = History::default();
        let now = START + 5 * SLOT_MS + MINUTE;
        history.observe(&[count("a", 1)], now);
        let file = history.file("game", now);
        for series in [&file.day, &file.week] {
            let last = series.from + series.step * (series.players.len() as u64 - 1);
            assert!(last <= now && now < last + series.step);
            assert_eq!(series.from % series.step, 0);
            assert_eq!(series.players.last(), Some(&Some(1)));
        }
    }

    #[test]
    fn servers_are_forgotten_after_a_day_and_the_total_after_a_week() {
        let mut history = History::default();
        history.observe(&[count("a", 5)], START);
        let later = START + 2 * DAY_MS;
        history.observe(&[], later);
        let file = history.file("game", later);
        assert!(file.servers.is_empty());
        assert!(file.week.players.contains(&Some(5)));

        history.observe(&[], START + 8 * DAY_MS);
        assert!(history.games.is_empty());
        // Another game has a file of its own, also without any players.
        let file = history.file("other", START + 8 * DAY_MS);
        assert_eq!(file.day.players[47], Some(0));
    }

    #[test]
    fn a_clock_that_was_ahead_leaves_nothing_behind() {
        let mut history = History::default();
        history.observe(&[count("a", 5)], START + 30 * DAY_MS);
        history.observe(&[count("a", 7)], START);
        assert_eq!(history.rounds.len(), 1);
        assert_eq!(history.file("game", START).servers["a"][47], Some(7));
    }
}
