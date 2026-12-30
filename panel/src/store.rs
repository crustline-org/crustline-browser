//! What the panel remembers: who may manage which server.
//!
//! The players of a server stay with the server. Only the last overview and the
//! last bans are kept, to show something while the server is off.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::Value;
use webauthn_rs::prelude::{Passkey, Uuid};

use crate::secret::hash;

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS accounts (
        id BLOB PRIMARY KEY,
        name TEXT NOT NULL,
        created INTEGER NOT NULL
    ) STRICT, WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS passkeys (
        id BLOB PRIMARY KEY,
        account BLOB NOT NULL REFERENCES accounts ON DELETE CASCADE,
        passkey TEXT NOT NULL
    ) STRICT, WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS sessions (
        token BLOB PRIMARY KEY,
        account BLOB NOT NULL REFERENCES accounts ON DELETE CASCADE,
        expires INTEGER NOT NULL
    ) STRICT, WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS servers (
        id BLOB PRIMARY KEY,
        overview TEXT,
        bans TEXT,
        seen INTEGER NOT NULL,
        phrase_saved INTEGER NOT NULL DEFAULT 0
    ) STRICT, WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS members (
        server BLOB NOT NULL REFERENCES servers ON DELETE CASCADE,
        account BLOB NOT NULL REFERENCES accounts ON DELETE CASCADE,
        role INTEGER NOT NULL,
        PRIMARY KEY (server, account)
    ) STRICT, WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS links (
        code BLOB PRIMARY KEY,
        server BLOB NOT NULL REFERENCES servers ON DELETE CASCADE,
        role INTEGER NOT NULL,
        expires INTEGER NOT NULL
    ) STRICT, WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS waiting (
        number INTEGER PRIMARY KEY AUTOINCREMENT,
        server BLOB NOT NULL REFERENCES servers ON DELETE CASCADE,
        player TEXT NOT NULL,
        nickname TEXT,
        ban TEXT,
        UNIQUE (server, player)
    ) STRICT;
    CREATE TABLE IF NOT EXISTS pages (
        id BLOB PRIMARY KEY,
        code TEXT NOT NULL UNIQUE,
        account BLOB REFERENCES accounts ON DELETE CASCADE,
        expires INTEGER NOT NULL
    ) STRICT, WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS page_servers (
        page BLOB NOT NULL REFERENCES pages ON DELETE CASCADE,
        server BLOB NOT NULL REFERENCES servers ON DELETE CASCADE,
        UNIQUE (page, server)
    ) STRICT;
";

/// What somebody may do with a server. Each one may do what those before may.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// See the players, ban them and lift bans.
    Bans = 1,
    /// Also change the card, the address and the updates.
    Full = 2,
    /// Also choose who else manages the server.
    Owner = 3,
}

impl Role {
    fn from_number(number: i64) -> Self {
        match number {
            3 => Self::Owner,
            2 => Self::Full,
            _ => Self::Bans,
        }
    }
}

pub type ServerId = [u8; 32];

/// The hash of the token in the browser that has the page for new servers.
pub type PageId = [u8; 32];

/// A page on which somebody adds servers.
pub struct Page {
    pub code: String,
    /// Who has it, once they have signed in on it.
    pub account: Option<Uuid>,
    pub servers: Vec<ServerId>,
}

pub struct Membership {
    pub server: ServerId,
    pub role: Role,
    pub overview: Option<Value>,
}

pub struct Member {
    pub account: Uuid,
    pub name: String,
    pub role: Role,
}

/// What the panel last knew of a server.
#[derive(Default)]
pub struct Known {
    pub overview: Option<Value>,
    pub bans: Option<Value>,
    pub seen: u64,
    pub phrase_saved: bool,
}

/// A ban, or the end of one, that the server has not heard of yet.
#[derive(Clone, Serialize)]
pub struct Waiting {
    #[serde(skip)]
    pub number: i64,
    pub player: String,
    pub nickname: Option<String>,
    /// `None` if a ban ends.
    pub ban: Option<Value>,
}

pub struct Store {
    db: Connection,
}

fn json(text: Option<String>) -> Option<Value> {
    serde_json::from_str(&text?).ok()
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::new(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::new(Connection::open_in_memory()?)
    }

    /// Fails if the file is not a whole database.
    pub fn check(path: &Path) -> Result<()> {
        let db = Connection::open(path)?;
        let found: String = db.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
        ensure!(found == "ok", "{found}");
        db.query_row("SELECT count(*) FROM accounts", [], |_| Ok(()))?;
        Ok(())
    }

    /// Writes a copy into a new file.
    pub fn copy_to(&self, path: &Path) -> Result<()> {
        let path = path.to_str().context("the path is not text")?;
        self.db.execute("VACUUM INTO ?1", [path])?;
        Ok(())
    }

    /// Grows with every change that this program made.
    pub fn changes(&self) -> u64 {
        self.db.total_changes()
    }

    fn new(db: Connection) -> Result<Self> {
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "foreign_keys", true)?;
        db.execute_batch(SCHEMA)?;
        Ok(Self { db })
    }

    /// Creates an account with its first passkey.
    pub fn add_account(&self, id: Uuid, name: &str, passkey: &Passkey, now: u64) -> Result<()> {
        let transaction = self.db.unchecked_transaction()?;
        transaction.execute(
            "INSERT INTO accounts VALUES (?, ?, ?)",
            params![id.as_bytes(), name, now],
        )?;
        transaction.execute(
            "INSERT INTO passkeys VALUES (?, ?, ?)",
            params![
                passkey.cred_id().as_slice(),
                id.as_bytes(),
                serde_json::to_string(passkey)?
            ],
        )?;
        Ok(transaction.commit()?)
    }

    pub fn passkey(&self, account: Uuid, id: &[u8]) -> Result<Option<Passkey>> {
        let found: Option<String> = self
            .db
            .query_row(
                "SELECT passkey FROM passkeys WHERE id = ? AND account = ?",
                params![id, account.as_bytes()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.map(|text| serde_json::from_str(&text)).transpose()?)
    }

    pub fn update_passkey(&self, passkey: &Passkey) -> Result<()> {
        self.db.execute(
            "UPDATE passkeys SET passkey = ? WHERE id = ?",
            params![
                serde_json::to_string(passkey)?,
                passkey.cred_id().as_slice()
            ],
        )?;
        Ok(())
    }

    pub fn add_session(&self, token: &str, account: Uuid, expires: u64) -> Result<()> {
        self.db.execute(
            "INSERT INTO sessions VALUES (?, ?, ?)",
            params![hash(token), account.as_bytes(), expires],
        )?;
        Ok(())
    }

    pub fn session(&self, token: &str, now: u64) -> Result<Option<Uuid>> {
        let account: Option<[u8; 16]> = self
            .db
            .query_row(
                "SELECT account FROM sessions WHERE token = ? AND expires > ?",
                params![hash(token), now],
                |row| row.get(0),
            )
            .optional()?;
        Ok(account.map(Uuid::from_bytes))
    }

    pub fn end_session(&self, token: &str) -> Result<()> {
        self.db
            .execute("DELETE FROM sessions WHERE token = ?", [hash(token)])?;
        Ok(())
    }

    /// Removes what has expired.
    pub fn tidy(&self, now: u64) -> Result<()> {
        self.db
            .execute("DELETE FROM sessions WHERE expires <= ?", [now])?;
        self.db
            .execute("DELETE FROM links WHERE expires <= ?", [now])?;
        self.db
            .execute("DELETE FROM pages WHERE expires <= ?", [now])?;
        Ok(())
    }

    /// A server is remembered from its first link on.
    pub fn add_server(&self, server: &ServerId, now: u64) -> Result<()> {
        self.db.execute(
            "INSERT INTO servers (id, seen) VALUES (?, ?) ON CONFLICT DO NOTHING",
            params![server, now],
        )?;
        Ok(())
    }

    pub fn saw(&self, server: &ServerId, now: u64) -> Result<()> {
        self.db.execute(
            "UPDATE servers SET seen = ? WHERE id = ?",
            params![now, server],
        )?;
        Ok(())
    }

    pub fn keep_overview(&self, server: &ServerId, overview: &Value) -> Result<()> {
        self.db.execute(
            "UPDATE servers SET overview = ? WHERE id = ?",
            params![overview.to_string(), server],
        )?;
        Ok(())
    }

    pub fn keep_bans(&self, server: &ServerId, bans: &Value) -> Result<()> {
        self.db.execute(
            "UPDATE servers SET bans = ? WHERE id = ?",
            params![bans.to_string(), server],
        )?;
        Ok(())
    }

    pub fn set_phrase_saved(&self, server: &ServerId) -> Result<()> {
        self.db
            .execute("UPDATE servers SET phrase_saved = 1 WHERE id = ?", [server])?;
        Ok(())
    }

    pub fn known(&self, server: &ServerId) -> Result<Known> {
        let known = self
            .db
            .query_row(
                "SELECT overview, bans, seen, phrase_saved FROM servers WHERE id = ?",
                [server],
                |row| {
                    Ok(Known {
                        overview: json(row.get(0)?),
                        bans: json(row.get(1)?),
                        seen: row.get(2)?,
                        phrase_saved: row.get(3)?,
                    })
                },
            )
            .optional()?;
        Ok(known.unwrap_or_default())
    }

    pub fn add_link(&self, code: &str, server: &ServerId, role: Role, expires: u64) -> Result<()> {
        self.db.execute(
            "INSERT INTO links VALUES (?, ?, ?, ?)",
            params![hash(code), server, role as i64, expires],
        )?;
        Ok(())
    }

    /// Looks at a link without using it.
    pub fn link(&self, code: &str, now: u64) -> Result<Option<(ServerId, Role)>> {
        let found = self
            .db
            .query_row(
                "SELECT server, role FROM links WHERE code = ? AND expires > ?",
                params![hash(code), now],
                |row| Ok((row.get(0)?, Role::from_number(row.get(1)?))),
            )
            .optional()?;
        Ok(found)
    }

    /// Uses up a link. Somebody who may do more already keeps that.
    pub fn follow(&self, code: &str, account: Uuid, now: u64) -> Result<Option<ServerId>> {
        let transaction = self.db.unchecked_transaction()?;
        let Some((server, role)) = self.link(code, now)? else {
            return Ok(None);
        };
        transaction.execute("DELETE FROM links WHERE code = ?", [hash(code)])?;
        transaction.execute(
            "INSERT INTO members VALUES (?, ?, ?)
             ON CONFLICT DO UPDATE SET role = max(role, excluded.role)",
            params![server, account.as_bytes(), role as i64],
        )?;
        transaction.commit()?;
        Ok(Some(server))
    }

    pub fn add_page(&self, id: &PageId, code: &str, expires: u64) -> Result<()> {
        self.db.execute(
            "INSERT INTO pages (id, code, expires) VALUES (?, ?, ?)",
            params![id, code, expires],
        )?;
        Ok(())
    }

    pub fn page(&self, id: &PageId, now: u64) -> Result<Option<Page>> {
        let page = self
            .db
            .query_row(
                "SELECT code, account FROM pages WHERE id = ? AND expires > ?",
                params![id, now],
                |row| {
                    let account: Option<[u8; 16]> = row.get(1)?;
                    Ok(Page {
                        code: row.get(0)?,
                        account: account.map(Uuid::from_bytes),
                        servers: Vec::new(),
                    })
                },
            )
            .optional()?;
        let Some(mut page) = page else {
            return Ok(None);
        };
        let mut query = self
            .db
            .prepare("SELECT server FROM page_servers WHERE page = ? ORDER BY rowid")?;
        let servers = query.query_map([id], |row| row.get(0))?;
        page.servers = servers.collect::<Result<_, _>>()?;
        Ok(Some(page))
    }

    pub fn page_with_code(&self, code: &str, now: u64) -> Result<Option<PageId>> {
        let found = self
            .db
            .query_row(
                "SELECT id FROM pages WHERE code = ? AND expires > ?",
                params![code, now],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found)
    }

    /// Uses up the link of a server that was just installed. The server belongs
    /// to whoever has the page. A link that was used before changes nothing.
    pub fn add_to_page(&self, id: &PageId, link: &str, now: u64) -> Result<()> {
        let Some((server, Role::Owner)) = self.link(link, now)? else {
            return Ok(());
        };
        self.db.execute(
            "INSERT INTO page_servers VALUES (?, ?) ON CONFLICT DO NOTHING",
            params![id, server],
        )?;
        match self.page(id, now)?.and_then(|page| page.account) {
            Some(account) => self.follow(link, account, now).map(drop),
            None => {
                self.db
                    .execute("DELETE FROM links WHERE code = ?", [hash(link)])?;
                Ok(())
            }
        }
    }

    /// Makes an account the owner of the servers on a page, and of those that
    /// come to it later.
    pub fn claim_page(&self, id: &PageId, account: Uuid) -> Result<()> {
        let transaction = self.db.unchecked_transaction()?;
        // Another account that has the page keeps it.
        let changed = transaction.execute(
            "UPDATE pages SET account = ?1 WHERE id = ?2 AND (account IS NULL OR account = ?1)",
            params![account.as_bytes(), id],
        )?;
        ensure!(changed == 1, "the page belongs to somebody else");
        transaction.execute(
            "INSERT INTO members SELECT server, ?, ? FROM page_servers WHERE page = ?
             ON CONFLICT DO UPDATE SET role = max(role, excluded.role)",
            params![account.as_bytes(), Role::Owner as i64, id],
        )?;
        Ok(transaction.commit()?)
    }

    pub fn role(&self, server: &ServerId, account: Uuid) -> Result<Option<Role>> {
        let role = self
            .db
            .query_row(
                "SELECT role FROM members WHERE server = ? AND account = ?",
                params![server, account.as_bytes()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(role.map(Role::from_number))
    }

    pub fn servers(&self, account: Uuid) -> Result<Vec<Membership>> {
        let mut query = self.db.prepare(
            "SELECT server, role, overview FROM members JOIN servers ON servers.id = server
             WHERE account = ? ORDER BY members.server",
        )?;
        let rows = query.query_map([account.as_bytes()], |row| {
            Ok(Membership {
                server: row.get(0)?,
                role: Role::from_number(row.get(1)?),
                overview: json(row.get(2)?),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn members(&self, server: &ServerId) -> Result<Vec<Member>> {
        let mut query = self.db.prepare(
            "SELECT account, name, role FROM members JOIN accounts ON accounts.id = account
             WHERE server = ? ORDER BY role DESC, created",
        )?;
        let rows = query.query_map([server], |row| {
            Ok(Member {
                account: Uuid::from_bytes(row.get(0)?),
                name: row.get(1)?,
                role: Role::from_number(row.get(2)?),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn remove_member(&self, server: &ServerId, account: Uuid) -> Result<()> {
        self.db.execute(
            "DELETE FROM members WHERE server = ? AND account = ?",
            params![server, account.as_bytes()],
        )?;
        Ok(())
    }

    /// Forgets a server with everything about it.
    pub fn remove_server(&self, server: &ServerId) -> Result<()> {
        self.db
            .execute("DELETE FROM servers WHERE id = ?", [server])?;
        Ok(())
    }

    /// Only the last decision about a player counts. Returns its number.
    pub fn wait(&self, server: &ServerId, waiting: &Waiting) -> Result<i64> {
        let count: u64 = self.db.query_row(
            "SELECT count(*) FROM waiting WHERE server = ?",
            [server],
            |row| row.get(0),
        )?;
        ensure!(count < 1000, "too much waits for this server");
        self.db.execute(
            "INSERT OR REPLACE INTO waiting (server, player, nickname, ban) VALUES (?, ?, ?, ?)",
            params![
                server,
                waiting.player,
                waiting.nickname,
                waiting.ban.as_ref().map(Value::to_string)
            ],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn waiting(&self, server: &ServerId) -> Result<Vec<Waiting>> {
        let mut query = self.db.prepare(
            "SELECT number, player, nickname, ban FROM waiting WHERE server = ? ORDER BY number",
        )?;
        let rows = query.query_map([server], |row| {
            Ok(Waiting {
                number: row.get(0)?,
                player: row.get(1)?,
                nickname: row.get(2)?,
                ban: json(row.get(3)?),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn told(&self, number: i64) -> Result<()> {
        self.db
            .execute("DELETE FROM waiting WHERE number = ?", [number])?;
        Ok(())
    }
}
