//! Translations. The English text is the key; `locales/<lang>.txt` holds
//! `English = translation` lines, so a language is one file and one entry here.
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Code, own name, table (none for English).
pub const LANGS: &[(&str, &str, &str)] = &[("en", "English", ""), ("ja", "日本語", include_str!("../locales/ja.txt"))];

static CURRENT: AtomicUsize = AtomicUsize::new(0);

/// Pick a language by code or locale name such as `ja-JP`; false if unknown.
pub fn set_lang(code: &str) -> bool {
    let code = code.to_lowercase();
    let i = LANGS.iter().position(|l| code == l.1.to_lowercase() || code.split(['-', '_', '.']).next() == Some(l.0));
    if let Some(i) = i {
        CURRENT.store(i, Ordering::Relaxed);
    }
    i.is_some()
}

pub fn lang() -> &'static str {
    LANGS[CURRENT.load(Ordering::Relaxed)].0
}

pub fn japanese() -> bool {
    lang() == "ja"
}

pub(crate) fn table(i: usize) -> &'static HashMap<&'static str, &'static str> {
    static TABLES: OnceLock<Vec<HashMap<&'static str, &'static str>>> = OnceLock::new();
    &TABLES.get_or_init(|| {
        LANGS.iter().map(|l| l.2.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once(" = ")).collect()).collect()
    })[i]
}

pub fn tr(key: &'static str) -> &'static str {
    table(CURRENT.load(Ordering::Relaxed)).get(key).copied().unwrap_or(key)
}

/// A translatable text with values for its `{}` places.
#[derive(Clone, Debug, PartialEq)]
pub struct Msg {
    pub key: &'static str,
    pub args: Vec<String>,
}

impl Msg {
    fn fill(&self, text: &str) -> String {
        let mut args = self.args.iter();
        let mut out = String::new();
        for (i, part) in text.split("{}").enumerate() {
            if i > 0 {
                out += args.next().map_or("", |s| s);
            }
            out += part;
        }
        out
    }
    /// For AI, which gets the same words whatever language the window has.
    pub fn english(&self) -> String {
        self.fill(self.key)
    }
}

impl std::fmt::Display for Msg {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.fill(tr(self.key)))
    }
}

/// Every translatable text goes through this macro, which lets a test find
/// those without a translation.
#[macro_export]
macro_rules! m {
    ($s:literal $(, $a:expr)*) => { $crate::i18n::Msg { key: $s, args: vec![$($a.to_string()),*] } };
}

/// Quoted texts following `marker` in a source file.
pub fn literals(source: &str, marker: &str) -> Vec<String> {
    let mut out = vec![];
    for part in source.split(marker).skip(1) {
        let mut s = String::new();
        let mut it = part.chars();
        while let Some(c) = it.next() {
            match c {
                '"' => break,
                '\\' => s.extend(it.next()),
                c => s.push(c),
            }
        }
        out.push(s);
    }
    out
}

/// Texts of `keys` missing from some language.
pub fn missing(keys: impl IntoIterator<Item = String>) -> Vec<String> {
    let keys: std::collections::BTreeSet<String> = keys.into_iter().collect();
    (1..LANGS.len())
        .flat_map(|i| keys.iter().filter(move |k| !table(i).contains_key(k.as_str())).map(move |k| format!("{}: {k}", LANGS[i].0)))
        .collect()
}
