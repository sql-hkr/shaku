//! Everything around the engine that needs no window.
pub mod cli;
pub mod compare;
pub mod connect;
pub mod files;
pub mod licenses;
pub mod live;
pub mod mcp;
pub mod printer;
pub mod recovery;
pub mod say;
mod splice;
pub mod updates;
pub mod versions;

use std::path::PathBuf;

/// Where the window has its settings, and all else that Shaku keeps for itself.
pub fn data_folder() -> Option<PathBuf> {
    let home = std::env::home_dir();
    let var = |n: &str| std::env::var_os(n).map(PathBuf::from).filter(|p| p.is_absolute());
    if cfg!(target_os = "macos") {
        Some(home?.join("Library/Application Support/shaku"))
    } else if cfg!(windows) {
        Some(var("APPDATA")?.join("shaku").join("data"))
    } else {
        Some(var("XDG_DATA_HOME").or_else(|| Some(home?.join(".local/share")))?.join("shaku"))
    }
}
