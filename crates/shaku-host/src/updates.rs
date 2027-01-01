//! Asks GitHub for the newest version. Nothing is downloaded, and only the window asks.
use serde::Deserialize;
use std::process::{Command, Stdio};

const LIST: &str = "https://api.github.com/repos/sql-hkr/shaku/releases?per_page=10";
/// How long an answer counts, in seconds.
pub const DAY: u64 = 24 * 60 * 60;

/// `1.2.3`, and nothing else.
fn number(s: &str) -> Option<[u32; 3]> {
    let v: Vec<u32> = s.split('.').map(|n| if n.bytes().all(|b| b.is_ascii_digit()) { n.parse().ok() } else { None }).collect::<Option<_>>()?;
    v.try_into().ok()
}

pub fn newer(version: &str, than: &str) -> bool {
    matches!((number(version), number(than)), (Some(a), Some(b)) if a > b)
}

/// The address is put together here, so that no answer can lead anywhere else.
pub fn page(version: &str) -> String {
    format!("https://github.com/sql-hkr/shaku/releases/tag/v{version}")
}

fn newest(answer: &[u8]) -> Option<String> {
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
    }
    let all: Vec<Release> = serde_json::from_slice(answer).ok()?;
    all.iter().filter_map(|r| r.tag_name.strip_prefix('v')).filter_map(|v| Some((number(v)?, v))).max().map(|(_, v)| v.into())
}

/// Takes up to 15 seconds. None without a network, or without `curl`, which macOS and Windows have.
pub fn ask() -> Option<String> {
    let mut c = Command::new("curl");
    c.args(["--fail", "--silent", "--proto", "=https", "--max-time", "15", "--max-filesize", "2000000", LIST]);
    #[cfg(windows)]
    {
        // Or a black window appears for a moment.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut c, CREATE_NO_WINDOW);
    }
    let out = c.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    if out.status.success() { newest(&out.stdout) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(newer("0.10.0", "0.9.9") && newer("1.0.0", "0.99.0"));
        assert!(!newer("0.1.0", "0.1.0") && !newer("0.1.0", "0.2.0"));
        for s in ["", "1", "1.2", "1.2.3.4", "1.2.x", "1.2.3-rc1", "1..3", "+1.2.3", "1.2.99999999999"] {
            assert!(!newer(s, "0.0.0"), "{s}");
        }
    }

    #[test]
    fn the_newest_of_the_answer() {
        let a = br#"[{"tag_name":"v0.9.0","prerelease":true},{"tag_name":"v0.10.0"},{"tag_name":"nightly"},{"tag_name":"v9.9.9/../../evil"}]"#;
        assert_eq!(newest(a).as_deref(), Some("0.10.0"));
        for a in ["[]", "{\"message\":\"rate limit\"}", "<html>", ""] {
            assert_eq!(newest(a.as_bytes()), None);
        }
    }
}
