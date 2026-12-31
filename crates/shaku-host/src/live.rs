//! Lets a window show what an MCP server draws, while it is drawing.
//!
//! Each server has a folder with a lock in it, and puts its drawing there after every change. A
//! window looks into the folders whose lock is held. The other way, it leaves the ids of the
//! selected objects, so that people can point at things.
use crate::recovery::private_dir;
use serde::{Deserialize, Serialize};
use shaku_core::{Document, Id};
use shaku_engine::Cursor;
use shaku_io::Format;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

const LOCK: &str = "lock";
const WINDOW: &str = "window";
const DRAWING: &str = "drawing.shaku";
const SELECTED: &str = "selected.json";

/// Next to the settings of the window.
pub fn folder() -> Option<PathBuf> {
    let home = std::env::home_dir();
    let var = |n: &str| std::env::var_os(n).map(PathBuf::from).filter(|p| p.is_absolute());
    let data = if cfg!(target_os = "macos") {
        home?.join("Library/Application Support/shaku")
    } else if cfg!(windows) {
        var("APPDATA")?.join("shaku").join("data")
    } else {
        var("XDG_DATA_HOME").or_else(|| Some(home?.join(".local/share")))?.join("shaku")
    };
    Some(data.join("live"))
}

/// What goes with the drawing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct News {
    pub path: Option<PathBuf>,
    /// The file holds just this.
    pub saved: bool,
    /// Ids of the objects in their order: files do not keep them.
    pub ids: Vec<Id>,
    /// The new and changed ones.
    pub changed: Vec<Id>,
    /// Where the AI is at work.
    pub cursor: Option<Cursor>,
    /// The commands that led to it.
    pub said: String,
    /// Name of the AI program; empty if it told none.
    pub who: String,
}

fn locked(p: &Path) -> bool {
    File::options().read(true).write(true).open(p).is_ok_and(|f| f.try_lock().is_err())
}

fn hold(p: &Path) -> io::Result<File> {
    let f = File::options().read(true).write(true).create(true).truncate(false).open(p)?;
    f.try_lock()?;
    Ok(f)
}

/// Is there a window that would show it?
pub fn watched(root: &Path) -> bool {
    locked(&root.join(WINDOW))
}

/// The side of the server.
pub struct Feed {
    dir: PathBuf,
    lock: Option<File>,
    jobs: Option<Sender<(Box<Document>, News)>>,
    worker: Option<JoinHandle<()>>,
}

impl Feed {
    pub fn start(root: &Path) -> io::Result<Feed> {
        private_dir(root)?;
        // What servers left that did not end in order.
        for d in fs::read_dir(root)?.flatten().map(|e| e.path()).filter(|p| p.join(LOCK).exists() && !locked(&p.join(LOCK))) {
            let _ = fs::remove_dir_all(d);
        }
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let dir = root.join(format!("{now}-{}", std::process::id()));
        private_dir(&dir)?;
        let lock = hold(&dir.join(LOCK))?;
        let (jobs, todo) = channel::<(Box<Document>, News)>();
        let (to, up) = (dir.join(DRAWING), root.to_path_buf());
        let worker = std::thread::spawn(move || {
            let mut last: Option<(Box<Document>, News)> = None;
            loop {
                // Nothing is written as long as nobody looks.
                let next = if last.is_some() { todo.recv_timeout(Duration::from_millis(300)) } else { todo.recv().map_err(|_| RecvTimeoutError::Disconnected) };
                let over = matches!(next, Err(RecvTimeoutError::Disconnected));
                // Only the latest state is of interest, but all that was said and done.
                for (doc, mut news) in next.into_iter().chain(todo.try_iter()) {
                    if let Some((_, old)) = last.take() {
                        news.said = [old.said, news.said].join("\n");
                        news.changed.extend(old.changed);
                    }
                    last = Some((doc, news));
                }
                if last.is_some() && watched(&up)
                    && let Some((doc, news)) = last.take()
                {
                    let _ = write(&to, &doc, &news);
                }
                if over {
                    break;
                }
            }
        });
        Ok(Feed { dir, lock: Some(lock), jobs: Some(jobs), worker: Some(worker) })
    }

    /// Returns at once.
    pub fn publish(&self, doc: &Document, news: News) {
        if let Some(s) = &self.jobs {
            let ids = doc.all_ids();
            let _ = s.send((Box::new(doc.snapshot()), News { ids, ..news }));
        }
    }

    /// What is selected in the window.
    pub fn selected(&self) -> Vec<Id> {
        fs::read(self.dir.join(SELECTED)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
        self.lock = None;
        // A window that looks takes the last state and then removes it.
        if !self.dir.parent().is_some_and(watched) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

fn write(p: &Path, doc: &Document, news: &News) -> Result<(), String> {
    let doc = shaku_io::save_bytes(doc, Format::Shaku).map_err(|e| e.to_string())?;
    let mut out = br#"{"live":"#.to_vec();
    serde_json::to_writer(&mut out, news).map_err(|e| e.to_string())?;
    out.push(b',');
    out.extend(&doc[1..]);
    shaku_io::write_file(p, &out).map_err(|e| e.to_string())
}

fn read(p: &Path) -> Option<(Document, News)> {
    #[derive(Deserialize)]
    struct Head {
        live: News,
    }
    let b = fs::read(p).ok()?;
    let news = serde_json::from_slice::<Head>(&b).ok()?.live;
    let (mut doc, _) = shaku_io::load_bytes(&b, Some(Format::Shaku)).ok()?;
    shaku_symbols::restore(&mut doc);
    Some((doc, news))
}

pub enum Change {
    Drawing(PathBuf, Box<Document>, News),
    /// The server is gone.
    Ended(PathBuf),
}

/// The side of the window.
pub struct Watcher {
    root: PathBuf,
    _lock: Option<File>,
    seen: HashMap<PathBuf, SystemTime>,
    since: SystemTime,
}

impl Watcher {
    pub fn start(root: &Path) -> io::Result<Watcher> {
        private_dir(root)?;
        // The times of files are behind the clock, by up to 16 ms on Windows.
        let since = SystemTime::now() - Duration::from_millis(100);
        // With several windows, one holding it is enough.
        Ok(Watcher { root: root.into(), _lock: hold(&root.join(WINDOW)).ok(), seen: HashMap::new(), since })
    }

    /// Are there servers to look after?
    pub fn busy(&self) -> bool {
        !self.seen.is_empty()
    }

    pub fn poll(&mut self) -> Vec<Change> {
        let mut out = vec![];
        let dirs = fs::read_dir(&self.root).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join(LOCK).exists());
        for d in dirs.collect::<Vec<_>>() {
            // Asked first: what is read after the end is the last state.
            let running = locked(&d.join(LOCK));
            let f = d.join(DRAWING);
            // A server may come and go between two looks. What is older was left by a crash.
            if let Ok(now) = fs::metadata(&f).and_then(|m| m.modified())
                && (running || self.seen.contains_key(&d) || now >= self.since)
                && self.seen.get(&d) != Some(&now)
                && let Some((doc, news)) = read(&f)
            {
                self.seen.insert(d.clone(), now);
                out.push(Change::Drawing(d.clone(), Box::new(doc), news));
            }
            if !running && self.seen.remove(&d).is_some() {
                let _ = fs::remove_dir_all(&d);
                out.push(Change::Ended(d));
            }
        }
        let gone: Vec<PathBuf> = self.seen.keys().filter(|d| !d.exists()).cloned().collect();
        for d in gone {
            self.seen.remove(&d);
            out.push(Change::Ended(d));
        }
        out
    }

}

/// Tells a server what is selected in the window.
pub fn select(dir: &Path, ids: &[Id]) {
    if let Ok(b) = serde_json::to_vec(ids) {
        let _ = shaku_io::write_file(&dir.join(SELECTED), &b);
    }
}
