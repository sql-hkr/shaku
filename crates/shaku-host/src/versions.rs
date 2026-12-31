//! What was in a drawing file before it was saved over.
//!
//! Each file has a folder of its own, away from the drawing. The versions in it are copies of the
//! file, byte for byte, so that they can also be opened by hand. Their names say when they were
//! kept and when they had been saved, in milliseconds since 1970.
use crate::recovery::private_dir;
use shaku_io::Format;
use std::ffi::c_int;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How many of each drawing, unless chosen otherwise.
pub const NUMBER: usize = 20;
/// All of them together, in bytes.
const SPACE: u64 = 1_000_000_000;
/// Holds the number chosen. Not with the settings of the window, as programs without one save too.
const CHOSEN: &str = "number";

#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub file: PathBuf,
    /// When this state of the drawing was saved.
    pub at: SystemTime,
    pub size: u64,
    kept: u64,
}

#[derive(Clone, Debug)]
pub struct Versions {
    dir: PathBuf,
}

fn ms(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

/// Those in one folder, the newest first.
fn within(dir: &Path) -> Vec<Version> {
    let one = |e: fs::DirEntry| {
        let file = e.path();
        // Files half written have another ending.
        Format::from_path(&file)?;
        let (kept, at) = file.file_stem()?.to_str()?.split_once('-')?;
        let (kept, at) = (kept.parse().ok()?, UNIX_EPOCH.checked_add(Duration::from_millis(at.parse().ok()?))?);
        Some(Version { size: e.metadata().ok()?.len(), at, kept, file })
    };
    let mut v: Vec<Version> = fs::read_dir(dir).into_iter().flatten().flatten().filter_map(one).collect();
    v.sort_by_key(|v| std::cmp::Reverse(v.kept));
    v
}

impl Versions {
    /// Next to the settings of the window.
    pub fn standard() -> Option<Versions> {
        crate::data_folder().map(|d| Versions::at(&d.join("versions")))
    }
    pub fn at(dir: &Path) -> Versions {
        Versions { dir: dir.into() }
    }

    /// How many of each drawing are kept; 0 for none.
    pub fn number(&self) -> usize {
        fs::read_to_string(self.dir.join(CHOSEN)).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(NUMBER)
    }
    /// Those there already stay until the drawing is saved again; with 0, for good.
    pub fn choose(&self, n: usize) -> Result<(), String> {
        private_dir(&self.dir).map_err(|e| e.to_string())?;
        shaku_io::write_file(&self.dir.join(CHOSEN), n.to_string().as_bytes()).map_err(|e| e.to_string())
    }

    /// The name is for people who look into the folder, the number tells drawings of one name apart.
    fn folder(&self, path: &Path) -> Option<PathBuf> {
        let path = std::path::absolute(path).ok()?;
        let name = path.file_name()?;
        // Not of the file itself, which may be gone.
        let whole = path.parent()?.canonicalize().ok()?.join(name);
        // FNV-1a: the hash of the standard library may change with its version.
        let hash = whole.as_os_str().as_encoded_bytes().iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3));
        let stem: String = path.file_stem()?.to_string_lossy().chars().take(40).collect();
        Some(self.dir.join(format!("{stem}-{hash:016x}")))
    }

    /// Earlier states of a drawing, the newest first.
    pub fn list(&self, path: &Path) -> Vec<Version> {
        self.folder(path).map(|d| within(&d)).unwrap_or_default()
    }

    /// Keep what is in the file, before `new` takes its place.
    pub fn keep(&self, path: &Path, new: &[u8]) -> Result<(), String> {
        let number = self.number();
        if number == 0 || Format::from_path(path).is_none() || !path.is_file() {
            return Ok(());
        }
        let old = fs::read(path).map_err(|e| e.to_string())?;
        if old == new || old.is_empty() {
            return Ok(());
        }
        let dir = self.folder(path).ok_or("no folder")?;
        private_dir(&dir).map_err(|e| e.to_string())?;
        let before = within(&dir);
        // Behind the others, even if the clock was set back.
        let kept = ms(SystemTime::now()).max(before.first().map_or(0, |v| v.kept + 1));
        let at = fs::metadata(path).and_then(|m| m.modified()).map_or(kept, ms);
        let ext = path.extension().unwrap_or_default().to_string_lossy();
        shaku_io::write_file(&dir.join(format!("{kept}-{at}.{ext}")), &old).map_err(|e| e.to_string())?;
        for v in before.iter().skip(number - 1) {
            let _ = fs::remove_file(&v.file);
        }
        self.tidy(SPACE, kept);
        Ok(())
    }

    /// The oldest go when all of them take more than `space`, but never the one just kept.
    fn tidy(&self, space: u64, latest: u64) {
        let dirs: Vec<PathBuf> = fs::read_dir(&self.dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        let mut all: Vec<Version> = dirs.iter().flat_map(|d| within(d)).collect();
        let mut sum: u64 = all.iter().map(|v| v.size).sum();
        all.sort_by_key(|v| v.kept);
        for v in all.iter().filter(|v| v.kept < latest) {
            if sum <= space {
                break;
            }
            if fs::remove_file(&v.file).is_ok() {
                sum -= v.size;
            }
        }
        // Only empty ones can be removed like this.
        dirs.iter().for_each(|d| drop(fs::remove_dir(d)));
    }
}

/// `2026-12-31 14:05`, as the clocks here show it.
pub fn date(t: SystemTime) -> String {
    /// `struct tm`: all systems begin with the same nine numbers. What some have after them fits too.
    #[repr(C, align(8))]
    struct Tm([c_int; 16]);
    unsafe extern "C" {
        #[cfg(unix)]
        fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
        #[cfg(windows)]
        fn _localtime64_s(out: *mut Tm, t: *const i64) -> c_int;
    }
    let (s, mut tm) = ((ms(t) / 1000) as i64, Tm([0; 16]));
    // SAFETY: both only read the number and fill the structure, which is large enough.
    #[cfg(unix)]
    let ok = !unsafe { localtime_r(&s, &mut tm) }.is_null();
    #[cfg(windows)]
    let ok = unsafe { _localtime64_s(&mut tm, &s) } == 0;
    let [_, min, hour, day, month, year, ..] = tm.0;
    if ok { format!("{:04}-{:02}-{day:02} {hour:02}:{min:02}", year + 1900, month + 1) } else { String::new() }
}

/// `75 KB`, `1.2 MB`
pub fn size(n: u64) -> String {
    match n {
        0..1_000_000 => format!("{} KB", n.div_ceil(1000)),
        _ => format!("{:.1} MB", n as f64 / 1e6),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_make_room() {
        let root = std::env::temp_dir().join(format!("shaku-space-{}", std::process::id()));
        let (v, a, b) = (Versions::at(&root), root.join("a-1"), root.join("b-2"));
        for (d, kept) in [(&a, 1), (&b, 2), (&b, 3), (&b, 4)] {
            fs::create_dir_all(d).unwrap();
            fs::write(d.join(format!("{kept}-0.jww")), [0; 100]).unwrap();
        }
        let left = |d: &Path| within(d).iter().map(|v| v.kept).collect::<Vec<_>>();
        v.tidy(400, 4);
        assert_eq!((left(&a), left(&b)), (vec![1], vec![4, 3, 2]));
        // The folder that gets empty goes too.
        v.tidy(250, 4);
        assert_eq!((a.exists(), left(&b)), (false, vec![4, 3]));
        v.tidy(10, 4);
        assert_eq!(left(&b), [4]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn dates_and_sizes() {
        // Noon in Greenwich on 1 July 2026 is that day nearly everywhere, and time zones differ by quarters of an hour.
        let d = date(UNIX_EPOCH + Duration::from_secs(1_782_907_200));
        assert!(d.starts_with("2026-07-0") && d.len() == 16, "{d}");
        assert_eq!(d[14..].parse::<u32>().unwrap() % 15, 0, "{d}");
        assert_eq!([size(1), size(76_698), size(1_250_000)], ["1 KB", "77 KB", "1.2 MB"]);
    }
}
