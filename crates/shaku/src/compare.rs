//! Another file laid over the drawing, as long as the list of differences is open.
use crate::app::App;
use crate::places::{Place, Source};
use shaku_core::compare::Change;
use shaku_core::*;
use shaku_engine::m;
use shaku_host::compare::Compared;
use shaku_host::versions::{self, Version};
use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};

/// Files for which it takes longer are not compared again after each change.
const QUICK: Duration = Duration::from_millis(100);

pub struct Against {
    pub with: Compared,
    /// When it was compared, which tells one result from another.
    pub at: Instant,
    revision: u64,
    took: Duration,
}

impl Against {
    pub fn new(with: Compared, revision: u64) -> Against {
        Against { with, at: Instant::now(), revision, took: Duration::ZERO }
    }
    /// Another copy of the drawing may have the same number of a revision.
    pub fn stale(&mut self) {
        self.revision = u64::MAX;
    }
    /// What only the older file has, and what only the drawing has, on one sheet.
    pub fn sides(&self, space: Space) -> [BTreeSet<Id>; 2] {
        let of = |f: fn(&Change) -> Option<Id>| self.with.changes.iter().filter(|c| c.space == space && !c.gone).filter_map(f).collect();
        [of(|c| c.old), of(|c| c.new)]
    }
}

impl App {
    pub fn compare(&mut self, p: &Path) {
        self.against(|d, mine| Compared::open(d, mine, p));
    }

    pub fn compare_version(&mut self, of: &Path, v: &Version) {
        self.against(|d, mine| {
            let mut c = Compared::open_of(d, mine, &v.file, of)?;
            c.name = format!("{} ({})", c.name, versions::date(v.at));
            Ok(c)
        });
    }

    fn against(&mut self, open: impl FnOnce(&Document, Option<&Path>) -> Result<Compared, String>) {
        let t = self.tab();
        match open(&t.s.doc, t.path.as_deref()) {
            Ok(with) => {
                let t = self.tab();
                t.s.info(with.summary());
                let any = !with.changes.is_empty();
                t.against = any.then(|| Against::new(with, t.s.doc.revision()));
                t.list_differences();
                if any {
                    t.places.of = Source::Differences;
                    self.ui.places = true;
                }
            }
            Err(e) => self.fail(e),
        }
    }

    /// What has changed since may be a difference or no longer one.
    pub fn compare_again(&mut self) {
        let shown = self.ui.places;
        let t = self.tab();
        let now = t.s.doc.revision();
        if !shown || t.places.of != Source::Differences || t.s.command().is_some() {
            return;
        }
        let Some(a) = t.against.as_mut().filter(|a| a.revision != now && a.took < QUICK) else { return };
        let since = Instant::now();
        a.with.again(&t.s.doc);
        (a.at, a.revision, a.took) = (since, now, since.elapsed());
        t.list_differences();
    }

    /// The list as a table.
    pub fn save_differences(&mut self) {
        let Some(p) = self.ask_path("csv", "CSV") else { return };
        let t = self.tab();
        let Some(a) = &t.against else { return };
        match shaku_io::write_file(&p, a.with.csv().as_bytes()) {
            Ok(()) => t.s.info(m!("Wrote {}", p.display())),
            Err(e) => self.fail(m!("Cannot save {}: {}", p.display(), e).to_string()),
        }
    }
}

impl crate::app::Tab {
    fn list_differences(&mut self) {
        let spots = self.against.as_ref().map(|a| a.with.spots()).unwrap_or_default();
        // A sheet that is gone has no number here.
        let all = spots.into_iter().map(|s| Place { text: s.text, space: if s.gone { Space::MAX } else { s.space }, at: s.at, ids: vec![], old: false, did: None });
        self.places.list(Source::Differences).set(all.collect());
    }
}
