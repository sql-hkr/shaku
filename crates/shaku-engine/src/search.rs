//! Which commands somebody may mean who has typed a few letters: parts of a name, its letters with some left out,
//! or how the Japanese name is read, in Roman letters.
use crate::cmd::{COMMANDS, Command};
use crate::i18n;
use std::collections::HashMap;
use std::sync::OnceLock;

/// The best one first. Of those that fit equally well, the ones used last (`recent`, latest first) come before the others.
pub fn search(typed: &str, recent: &[String]) -> Vec<&'static Command> {
    let q = typed.to_uppercase();
    if q.is_empty() || q.contains(' ') {
        return vec![];
    }
    let low: String = typed.to_lowercase().chars().map(hiragana).collect();
    // Readings are for those who see the Japanese names.
    let read = i18n::japanese().then(readings);
    let fits = |i: usize, c: &Command| {
        let title = c.title().to_uppercase();
        let names = || std::iter::once(&c.name).chain(c.alias);
        if names().any(|n| *n == q) {
            return Some((0, 0));
        }
        if c.name.starts_with(&q) || title.starts_with(&q) {
            return Some((1, 0));
        }
        if names().any(|n| n.starts_with(&q)) {
            return Some((2, 0));
        }
        let read = read.and_then(|r| r[i].iter().filter_map(|r| r.fits(&low)).min());
        if let Some(r @ (3 | 4)) = read {
            return Some((r, 0));
        }
        if c.name.contains(&q) || title.contains(&q) {
            return Some((5, 0));
        }
        if let Some(r) = read {
            return Some((r, 0));
        }
        // The less there is between the letters, the better.
        names().filter(|n| n.is_ascii()).filter_map(|n| spread(n, &q)).min().map(|n| (7, n))
    };
    let last = |c: &Command| recent.iter().position(|r| r == c.name).unwrap_or(usize::MAX);
    let mut v: Vec<_> = COMMANDS.iter().enumerate().filter_map(|(i, c)| Some((fits(i, c)?, last(c), c))).collect();
    v.sort_by_key(|x| (x.0, x.1));
    v.into_iter().map(|x| x.2).take(8).collect()
}

/// `LMC` in `LAYMCUR`: where the last of the letters is, if the first is the first and all are there in this order.
fn spread(name: &str, q: &str) -> Option<usize> {
    if q.len() < 2 || name.as_bytes().first() != q.as_bytes().first() {
        return None;
    }
    let mut at = 0;
    for c in q.chars() {
        at += name.get(at..)?.find(c)? + 1;
    }
    Some(at)
}

/// A Japanese name in hiragana, and where its words begin.
struct Reading {
    kana: Vec<char>,
    words: Vec<usize>,
}

impl Reading {
    fn of(name: &str) -> Reading {
        let table = words();
        let c: Vec<char> = name.to_lowercase().chars().collect();
        let mut r = Reading { kana: vec![], words: vec![] };
        let (mut i, mut inside) = (0, false);
        while i < c.len() {
            let word = (1..=(c.len() - i).min(6)).rev().find_map(|n| Some((n, table.get(&*c[i..i + n].iter().collect::<String>())?)));
            if let Some((n, k)) = word {
                r.words.push(r.kana.len());
                r.kana.extend(k.chars());
                (i, inside) = (i + n, false);
                continue;
            }
            // Katakana and Latin letters stay together as one word, hiragana are an ending.
            let part = c[i].is_alphanumeric() || c[i] == 'ー';
            let long = part && !('ぁ'..='ん').contains(&c[i]);
            if long && !inside {
                r.words.push(r.kana.len());
            }
            inside = long;
            r.kana.extend(part.then(|| hiragana(c[i])));
            i += 1;
        }
        r
    }
    /// 3: all of it, 4: the beginning, 6: from a word within it.
    fn fits(&self, typed: &str) -> Option<i32> {
        match eat(&self.kana, typed) {
            Some(all) => Some(if all { 3 } else { 4 }),
            None => self.words.iter().any(|w| eat(&self.kana[*w..], typed).is_some()).then_some(6),
        }
    }
}

/// Of each command, in the order of the table.
fn readings() -> &'static [Vec<Reading>] {
    static ALL: OnceLock<Vec<Vec<Reading>>> = OnceLock::new();
    ALL.get_or_init(|| {
        let ja = i18n::table(i18n::LANGS.iter().position(|l| l.0 == "ja").unwrap_or(0));
        let names = |c: &'static Command| ja.get(c.label).copied().into_iter().chain(c.alias.iter().copied()).filter(|n| !n.is_ascii());
        COMMANDS.iter().map(|c| names(c).map(Reading::of).collect()).collect()
    })
}

fn words() -> &'static HashMap<&'static str, &'static str> {
    static ALL: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    ALL.get_or_init(|| include_str!("../locales/ja-yomi.txt").lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once(" = ")).collect())
}

fn hiragana(c: char) -> char {
    if ('ァ'..='ヶ').contains(&c) { char::from_u32(c as u32 - 0x60).unwrap_or(c) } else { c }
}

/// Whether what is typed is how this begins: `true` if it is all of it. People write し as `si` or `shi`, and the
/// last letters may be those of half a kana, so every way of writing is tried instead of choosing one.
fn eat(kana: &[char], typed: &str) -> Option<bool> {
    let Some(first) = typed.chars().next() else { return Some(kana.iter().all(|c| *c == 'ー')) };
    let (&k, rest) = kana.split_first()?;
    let mut best = None;
    let mut found = |r: Option<bool>| best = best.max(r);
    if k == first {
        found(eat(rest, &typed[first.len_utf8()..]));
    }
    match k {
        'ー' => found(eat(rest, typed)),
        // The next consonant twice.
        'っ' if first.is_ascii_alphabetic() => match typed.chars().nth(1) {
            None => found(eat(rest, typed).map(|_| false)),
            Some(second) if second == first || (first, second) == ('t', 'c') => found(eat(rest, &typed[1..])),
            _ => {}
        },
        _ => {}
    }
    for n in 1..=kana.len().min(2) {
        for s in spellings(&kana[..n]) {
            if let Some(typed) = typed.strip_prefix(s) {
                found(eat(&kana[n..], typed));
            } else if s.starts_with(typed) {
                found(Some(false));
            }
        }
    }
    best
}

/// Ways to write one kana, or one with a small one behind it.
fn spellings(kana: &[char]) -> &'static [String] {
    static ALL: OnceLock<HashMap<Vec<char>, Vec<String>>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        const ROWS: &[(&str, &str)] = &[
            ("あいうえお", ""), ("かきくけこ", "k"), ("さしすせそ", "s"), ("たちつてと", "t"), ("なにぬねの", "n"), ("はひふへほ", "h"), ("まみむめも", "m"), ("らりるれろ", "r"),
            ("がぎぐげご", "g"), ("ざじずぜぞ", "z"), ("だぢづでど", "d"), ("ばびぶべぼ", "b"), ("ぱぴぷぺぽ", "p"), ("ぁぃぅぇぉ", "x"), ("ぁぃぅぇぉ", "l"),
        ];
        const MORE: &str = "や ya|ゆ yu|よ yo|わ wa|を wo o|ん n nn m|っ xtu ltu|ゃ xya lya|ゅ xyu lyu|ょ xyo lyo|し shi|ち chi|つ tsu|ふ fu|じ ji|ー -|\
            しゃ sha|しゅ shu|しょ sho|しぇ she|ちゃ cha|ちゅ chu|ちょ cho|ちぇ che|じゃ ja jya|じゅ ju jyu|じょ jo jyo|じぇ je|\
            ふぁ fa|ふぃ fi|ふぇ fe|ふぉ fo|てぃ thi ti|でぃ dhi di|でゅ dhu du|うぃ wi|うぇ we|うぉ wo";
        let mut m: HashMap<Vec<char>, Vec<String>> = HashMap::new();
        for (row, c) in ROWS {
            for (k, v) in row.chars().zip("aiueo".chars()) {
                m.entry(vec![k]).or_default().push(format!("{c}{v}"));
                if v == 'i' && !matches!(*c, "" | "x" | "l") {
                    for (small, v) in "ゃゅょ".chars().zip("auo".chars()) {
                        m.entry(vec![k, small]).or_default().push(format!("{c}y{v}"));
                    }
                }
            }
        }
        for l in MORE.split('|') {
            let mut w = l.split_whitespace();
            let k = w.next().unwrap_or_default().chars().collect();
            m.entry(k).or_default().extend(w.map(String::from));
        }
        m
    });
    all.get(kana).map_or(&[], |v| v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(kana: &[char]) -> String {
        let mut out = String::new();
        let mut i = 0;
        while i < kana.len() {
            let n = if i + 1 < kana.len() && !spellings(&kana[i..i + 2]).is_empty() { 2 } else { 1 };
            let s = spellings(&kana[i..i + n]).first().cloned().unwrap_or_else(|| kana[i].to_string());
            out += &s;
            i += n;
        }
        out
    }

    #[test]
    fn every_name_can_be_read() {
        let mut unread = vec![];
        for (c, r) in COMMANDS.iter().zip(readings()) {
            for r in r {
                let s = written(&r.kana);
                if s.is_ascii() { assert_eq!(eat(&r.kana, &s), Some(true), "{} {s}", c.name) } else { unread.push((c.name, s)) }
            }
        }
        assert!(unread.is_empty(), "add the words to ja-yomi.txt: {unread:?}");
        // Every line is of use, and written once.
        let (text, used) = (include_str!("../locales/ja-yomi.txt"), i18n::LANGS[1].2.to_string() + &COMMANDS.iter().flat_map(|c| c.alias).copied().collect::<Vec<_>>().join("\n"));
        assert_eq!(text.lines().count() - 2, words().len());
        let idle: Vec<_> = words().keys().filter(|w| !used.contains(**w)).collect();
        assert!(idle.is_empty(), "{idle:?}");
    }

    #[test]
    fn roman_letters_in_all_their_ways() {
        let is = |name: &str, typed: &str| Reading::of(name).fits(typed);
        for s in ["hattingu", "hacchingu", "hatchingu", "haxtutinngu", "はっちんぐ"] {
            assert_eq!(is("ハッチング", s), Some(3), "{s}");
        }
        for s in ["h", "hat", "hatt", "hac", "hacch", "hattin"] {
            assert_eq!(is("ハッチング", s), Some(4), "{s}");
        }
        assert_eq!((is("コピー", "kopi"), is("コピー", "kopi-"), is("寸法", "sumpou"), is("寸法", "sunnpou")), (Some(3), Some(3), Some(3), Some(3)));
        assert_eq!((is("画層を合成", "gousei"), is("画層を合成", "sou"), is("移動", "ida")), (Some(6), None, None));
        assert_eq!((is("現在画層", "genzaig"), is("図形登録", "zukei"), is("図形登録", "tou")), (Some(4), Some(4), Some(6)));
    }
}
