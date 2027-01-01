//! Copies of unsaved drawings, for the case that the program ends unexpectedly.
//!
//! Every running program has a folder of its own and holds a lock in it. When the lock of a
//! folder can be taken, its program is gone, and the drawings in it wait to be restored.
//! A copy is an ordinary `.shaku` file with one more field, so that it can be opened by hand too.
use crate::files::Loss;
use serde::{Deserialize, Serialize};
use shaku_core::{Document, prof};
use shaku_io::Format;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::SystemTime;

/// What the drawing itself does not know.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    /// The file it was opened from or saved to.
    pub path: Option<PathBuf>,
    /// When that file was last changed, as far as the program knew.
    pub stamp: Option<SystemTime>,
    pub r12: bool,
    /// Number in the name of a drawing without a file.
    pub number: usize,
    pub at: SystemTime,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loss: Option<Loss>,
}

/// A copy left behind.
#[derive(Clone, Debug)]
pub struct Found {
    pub file: PathBuf,
    /// `None`: the copy cannot be read.
    pub meta: Option<Meta>,
}

enum Job {
    Write(u64, Box<Document>, Meta),
    Remove(u64),
}

/// The folder of this program, and those of programs that are gone.
pub struct Recovery {
    dir: PathBuf,
    old: Vec<(PathBuf, File)>,
    // Closed before the folder is removed; Windows insists.
    lock: Option<File>,
    jobs: Option<Sender<Job>>,
    worker: Option<JoinHandle<()>>,
    results: Receiver<Result<(), String>>,
}

const LOCK: &str = "lock";

fn lock_file(p: &Path) -> io::Result<File> {
    File::options().read(true).write(true).create(true).truncate(false).open(p)
}

fn copy(dir: &Path, key: u64) -> PathBuf {
    dir.join(format!("{key}.shaku"))
}

fn copies(dir: &Path) -> Vec<PathBuf> {
    let all = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    let mut v: Vec<PathBuf> = all.filter(|p| p.extension().is_some_and(|e| e == "shaku")).collect();
    v.sort();
    v
}

/// Only for the owner: the drawings may come from a private folder.
pub(crate) fn private_dir(p: &Path) -> io::Result<()> {
    let mut b = fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(p)
}

fn write(p: &Path, doc: &Document, meta: &Meta) -> Result<(), String> {
    let _p = prof::span("unsaved copy");
    let doc = shaku_io::save_bytes(doc, Format::Shaku).map_err(|e| e.to_string())?;
    let mut out = br#"{"recovery":"#.to_vec();
    serde_json::to_writer(&mut out, meta).map_err(|e| e.to_string())?;
    out.push(b',');
    out.extend(&doc[1..]);
    shaku_io::write_file(p, &out).map_err(|e| e.to_string())
}

fn meta(p: &Path) -> Option<Meta> {
    #[derive(Deserialize)]
    struct Head {
        recovery: Meta,
    }
    serde_json::from_slice::<Head>(&fs::read(p).ok()?).ok().map(|h| h.recovery)
}

impl Recovery {
    pub fn start(root: &Path) -> io::Result<Recovery> {
        private_dir(root)?;
        // One program at a time, or a folder just made would look abandoned.
        let gate = lock_file(&root.join(LOCK))?;
        gate.lock()?;
        let mut old = vec![];
        for dir in fs::read_dir(root)?.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()) {
            let Ok(lock) = lock_file(&dir.join(LOCK)) else { continue };
            if lock.try_lock().is_err() {
                continue;
            }
            if copies(&dir).is_empty() {
                drop(lock);
                let _ = fs::remove_dir_all(&dir);
            } else {
                old.push((dir, lock));
            }
        }
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let dir = root.join(format!("{now}-{}", std::process::id()));
        private_dir(&dir)?;
        let lock = lock_file(&dir.join(LOCK))?;
        lock.lock()?;

        let (jobs, todo) = channel();
        let (done, results) = channel();
        let to = dir.clone();
        // One thread keeps the order: a copy is never written after its removal.
        let worker = std::thread::spawn(move || {
            for j in todo {
                let r = match j {
                    Job::Write(k, doc, m) => write(&copy(&to, k), &doc, &m),
                    Job::Remove(k) => match fs::remove_file(copy(&to, k)) {
                        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.to_string()),
                        _ => Ok(()),
                    },
                };
                let _ = done.send(r);
            }
        });
        Ok(Recovery { dir, old, lock: Some(lock), jobs: Some(jobs), worker: Some(worker), results })
    }

    /// Keep a copy under `key`, replacing the one before. Returns at once.
    pub fn write(&self, key: u64, doc: &Document, meta: Meta) {
        self.send(Job::Write(key, Box::new(doc.snapshot()), meta));
    }

    pub fn remove(&self, key: u64) {
        self.send(Job::Remove(key));
    }

    fn send(&self, j: Job) {
        if let Some(s) = &self.jobs {
            let _ = s.send(j);
        }
    }

    /// How the jobs finished since the last call went.
    pub fn results(&self) -> Vec<Result<(), String>> {
        self.results.try_iter().collect()
    }

    /// Drawings of programs that are gone, oldest first.
    pub fn found(&self) -> Vec<Found> {
        let files = self.old.iter().flat_map(|(d, _)| copies(d));
        let mut v: Vec<Found> = files.map(|file| Found { meta: meta(&file), file }).collect();
        v.sort_by_key(|f| f.meta.as_ref().map(|m| m.at));
        v
    }

    /// Make a found copy the one of `key`. It is moved, so that it exists at any moment.
    pub fn adopt(&mut self, f: &Found, key: u64) -> io::Result<()> {
        fs::rename(&f.file, copy(&self.dir, key))?;
        self.forget(|d| copies(d).is_empty());
        Ok(())
    }

    /// Delete everything that was found.
    pub fn discard(&mut self) {
        self.forget(|_| true);
    }

    fn forget(&mut self, which: impl Fn(&Path) -> bool) {
        let (gone, kept) = std::mem::take(&mut self.old).into_iter().partition(|(d, _)| which(d));
        self.old = kept;
        for (dir, lock) in gone {
            drop(lock);
            let _ = fs::remove_dir_all(dir);
        }
    }
}

/// Finishes the jobs. Copies still there stay for the next start.
impl Drop for Recovery {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
        self.lock = None;
        if copies(&self.dir).is_empty() {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}
