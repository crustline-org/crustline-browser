//! Copies of the database in a storage of files, such as Bunny Storage. The
//! disk of a container may be lost with its machine, and then the copy is all
//! that is left.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use reqwest::{Client, StatusCode};
use sha2::{Digest, Sha256};

use crate::store::Store;
use crate::{Panel, now};

const LATEST: &str = "latest.db";
const DAY: u64 = 24 * 60 * 60;

pub struct Backups {
    client: Client,
    /// The folder, such as `https://storage.bunnycdn.com/zone/panel`.
    folder: String,
    key: String,
}

impl Backups {
    pub fn new(folder: &str, key: &str) -> Result<Self> {
        let is_local = folder.starts_with("http://127.0.0.1:");
        ensure!(
            folder.starts_with("https://") || is_local,
            "the address of the copies has to start with https://"
        );
        ensure!(!key.is_empty(), "the copies need a key");
        Ok(Self {
            client: Client::builder().timeout(Duration::from_secs(60)).build()?,
            folder: folder.trim_end_matches('/').to_owned(),
            key: key.to_owned(),
        })
    }

    /// Fetches the last copy if there is no database. Without an answer it
    /// fails: a panel that starts empty would soon replace the copy.
    pub async fn restore(&self, database: &Path) -> Result<bool> {
        if fs::exists(database)? {
            return Ok(false);
        }
        let request = self.client.get(format!("{}/{LATEST}", self.folder));
        let answer = request.header("AccessKey", &self.key).send().await?;
        if answer.status() == StatusCode::NOT_FOUND {
            return Ok(false);
        }
        let copy = answer.error_for_status()?.bytes().await?;
        let fetched = beside(database, "fetched");
        fs::write(&fetched, &copy)?;
        Store::check(&fetched).context("the copy of the database is damaged")?;
        fs::rename(&fetched, database)?;
        Ok(true)
    }

    async fn put(&self, name: &str, copy: Vec<u8>) -> Result<()> {
        let request = self.client.put(format!("{}/{name}", self.folder));
        let answer = request
            .header("AccessKey", &self.key)
            .header("Checksum", hex::encode_upper(Sha256::digest(&copy)))
            .body(copy)
            .send()
            .await?;
        answer.error_for_status()?;
        Ok(())
    }

    /// The last copy, and one for each day of the last month.
    pub async fn save(&self, panel: &Panel, database: &Path) -> Result<()> {
        let path = beside(database, "copy");
        if fs::exists(&path)? {
            fs::remove_file(&path)?;
        }
        panel.store().copy_to(&path)?;
        let copy = fs::read(&path)?;
        fs::remove_file(&path)?;
        let day = now() / 1000 / DAY % 30;
        self.put(&format!("day-{day:02}.db"), copy.clone()).await?;
        self.put(LATEST, copy).await
    }
}

fn beside(database: &Path, ending: &str) -> PathBuf {
    let mut name = database.as_os_str().to_owned();
    name.push(".");
    name.push(ending);
    name.into()
}
