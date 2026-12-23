//! Keeps the preview's records up to date, with the same sync as a pass, so that new
//! sync code meets the real ASA before it is deployed.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};

use super::{Shown, current, draw, show};
use crate::asa::Client;
use crate::build::{self, Input, LAST_FETCHED, Site};
use crate::catalog::Stage;
use crate::records::Folder;
use crate::seasons;
use crate::sync::{self, next_season};

/// How often to sync. A start within this time of the last sync waits for the rest of
/// it, because Pitchfork starts the preview again after every edit.
const EVERY: SignedDuration = SignedDuration::from_hours(1);

/// How often to look at the clock. One long wait would stretch while the Mac sleeps.
const LOOK: Duration = Duration::from_secs(60);

/// A site, and what it takes to sync it.
pub struct Syncing {
    folder: Folder,
    /// Every season in the program's list. The newest may not have arrived.
    listed: &'static [Stage],
    asa: Client,
    /// The records that the site was built from.
    input: Input,
    shown: Shown,
    /// When this last synced, or tried to.
    tried: Option<Timestamp>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Synced {
    /// It is too soon after the last one.
    NotDue,
    /// The records are the ones the site has.
    Unchanged,
    /// The records changed, so the site was built again.
    Rebuilt,
}

impl Syncing {
    /// Builds the site from the records as they are.
    pub fn new(folder: Folder, listed: &'static [Stage], asa: Client) -> Result<Self, String> {
        let input = Input::read(&folder, seasons::read(&folder, listed)?)?;
        let shown = show(draw(&input, &folder.checks()?)?);
        Ok(Self {
            folder,
            listed,
            asa,
            input,
            shown,
            tried: None,
        })
    }

    /// The site as it is now.
    pub fn site(&self) -> Arc<Site> {
        current(&self.shown)
    }

    pub(super) fn shown(&self) -> Shown {
        Arc::clone(&self.shown)
    }

    /// Syncs when it is due, until the program is stopped.
    pub(super) fn keep_syncing(mut self, clock: fn() -> Result<Timestamp, String>) {
        loop {
            if let Err(error) = clock().and_then(|now| self.sync_if_due(now)) {
                eprintln!("sync: {error}; the site stays as it was until the next sync");
            }
            thread::sleep(LOOK);
        }
    }

    /// Asks ASA for what is due, unless the last sync was within the hour, and builds
    /// the site again if the records aren't the ones it has. After an error, the site
    /// stays as it was, and the next try is an hour later.
    pub fn sync_if_due(&mut self, now: Timestamp) -> Result<Synced, String> {
        if is_recent(self.tried, now) {
            return Ok(Synced::NotDue);
        }
        self.tried = Some(now);
        let last = self.folder.preview_synced()?;
        if let Some(last) = last
            && is_recent(Some(last), now)
        {
            println!("sync: the last one was at {last}, so the next is an hour after it");
            self.tried = Some(last);
            return Ok(Synced::NotDue);
        }

        let lock = self.folder.lock()?;
        // Before asking, so that a sync that fails or is cut off counts too.
        self.folder.save_preview_synced(now)?;
        println!("sync: started at {now}");
        if let Some(asked) = next_season::ask(&self.folder, &self.asa, self.listed, now)? {
            asked.log();
        }
        let catalog = seasons::read(&self.folder, self.listed)?;
        sync::run(&self.folder, &self.asa, catalog, now)?.log();
        // Not only what this sync changed: `dev-load-records` may have run since.
        let input = Input::read(&self.folder, catalog)?;
        let checks = self.folder.checks()?;
        drop(lock);

        if input == self.input {
            let mut site = Site::clone(&self.site());
            let last_fetched = build::last_fetched(&checks, &input);
            site.files.insert(LAST_FETCHED.into(), last_fetched);
            self.replace(site);
            return Ok(Synced::Unchanged);
        }
        self.replace(draw(&input, &checks)?);
        self.input = input;
        println!("sync: the records changed, so the site was built again");
        Ok(Synced::Rebuilt)
    }

    fn replace(&self, site: Site) {
        *self.shown.write().expect("reading the site can't panic") = Arc::new(site);
    }
}

/// Whether a time is within the last hour. One in the future is from when the clock was
/// wrong, and mustn't hold anything up.
fn is_recent(time: Option<Timestamp>, now: Timestamp) -> bool {
    time.is_some_and(|time| time <= now && now.duration_since(time) < EVERY)
}
