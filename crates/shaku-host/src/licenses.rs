//! The licences of what Shaku is made of. `scripts/licenses.py` writes them when a package is made.
use std::path::{Path, PathBuf};

const FILE: &str = "licenses.txt";

/// There is none in a program that people built themselves.
pub fn find() -> Option<PathBuf> {
    beside(&std::env::current_exe().ok()?.canonicalize().ok()?)
}

/// In an app of macOS, next to the program on Windows, under `share` on Linux.
fn beside(program: &Path) -> Option<PathBuf> {
    let dir = program.parent()?;
    ["../Resources", "", "../share/doc/shaku"].iter().map(|d| dir.join(d).join(FILE)).find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn found_in_each_kind_of_package() {
        let root = std::env::temp_dir().join(format!("shaku-licenses-{}", std::process::id()));
        for (bin, doc) in [("a/MacOS", "a/Resources"), ("b", "b"), ("c/bin", "c/share/doc/shaku")] {
            let (bin, doc) = (root.join(bin), root.join(doc));
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::create_dir_all(&doc).unwrap();
            assert_eq!(beside(&bin.join("shaku")), None);
            std::fs::write(doc.join(FILE), "x").unwrap();
            assert_eq!(std::fs::read(beside(&bin.join("shaku")).unwrap()).unwrap(), b"x");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
