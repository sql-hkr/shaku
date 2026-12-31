//! Names for values in scripts, and `{…}`, which puts what is calculated into a line.
use crate::i18n::Msg;
use crate::refs::{self, Names};
use crate::{Cursor, cursor, input, m};
use shaku_core::Document;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Var {
    Num(f64),
    /// A point, several words, or any text.
    Text(String),
}

pub type Vars = BTreeMap<String, Var>;

/// As it is written into a line.
impl std::fmt::Display for Var {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            // 0.3, not 0.30000000000000004, and never -0.
            Var::Num(v) => write!(f, "{}", if v.abs() < 1e6 { (v * 1e9).round() / 1e9 } else { *v } + 0.0),
            Var::Text(s) => f.write_str(s),
        }
    }
}

/// What names mean while a line is read.
pub struct Scope<'a> {
    pub doc: &'a Document,
    pub names: &'a Names,
    pub vars: &'a Vars,
    pub cursor: Option<Cursor>,
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `w` in `w = 3*910`, and the rest.
pub fn assignment(line: &str) -> Option<(&str, &str)> {
    let (name, value) = line.split_once('=')?;
    let name = name.trim_end();
    is_name(name).then_some((name, value.trim()))
}

pub fn is_name(s: &str) -> bool {
    s.chars().all(word) && s.starts_with(|c: char| c.is_alphabetic() || c == '_')
}

/// Parts between `at`, but not inside quotes and brackets.
pub fn parts(s: &str, at: impl Fn(char) -> bool) -> Vec<&str> {
    let (mut out, mut from, mut depth, mut quoted, mut skip) = (vec![], 0, 0, false, false);
    for (i, c) in s.char_indices() {
        match c {
            _ if skip => skip = false,
            '\\' if quoted => skip = true,
            '"' => quoted = !quoted,
            _ if quoted => {}
            '(' | '{' => depth += 1,
            ')' | '}' => depth -= 1,
            c if depth <= 0 && at(c) => {
                out.push(&s[from..i]);
                from = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&s[from..]);
    out
}

impl Scope<'_> {
    /// A calculation with names in it, or a point.
    pub fn value(&self, s: &str) -> Result<Var, Msg> {
        let s = s.trim();
        if let Some(v) = self.vars.get(s) {
            return Ok(v.clone());
        }
        // From the cursor: `^`, `^F`, `^w/2,0`.
        if let Some(rest) = s.strip_prefix('^') {
            let dir = rest.len() == 1 && rest.to_uppercase().starts_with(['F', 'L', 'B', 'R']);
            let v = parts(rest, |c| c == ',');
            let rest = if rest.is_empty() || dir || rest.contains('<') { rest.into() } else { v.iter().map(|p| self.number(p).map(|n| Var::Num(n).to_string())).collect::<Result<Vec<_>, _>>()?.join(",") };
            let p = cursor::from(self.cursor, self.doc, self.names, &format!("^{rest}")).ok_or_else(|| self.unclear(s))??;
            return Ok(Var::Text(format!("{},{}", Var::Num(p.x), Var::Num(p.y))));
        }
        let v = parts(s, |c| c == ',');
        if v.len() > 1 {
            let v: Vec<String> = v.iter().map(|p| self.number(p).map(|n| Var::Num(n).to_string())).collect::<Result<_, _>>()?;
            return Ok(Var::Text(v.join(",")));
        }
        let plain = self.plain(s)?;
        if let Some(n) = input::number(&plain) {
            return Ok(Var::Num(n));
        }
        // A whole point such as MC1.2.
        if plain != s && input::point(&plain, None).is_some() {
            return Ok(Var::Text(plain));
        }
        Err(self.unclear(s))
    }

    fn number(&self, s: &str) -> Result<f64, Msg> {
        input::number(&self.plain(s.trim())?).ok_or_else(|| self.unclear(s))
    }

    fn unclear(&self, s: &str) -> Msg {
        let s = s.trim();
        let mut unknown = None;
        self.words(s, |w, call| {
            if !call && !w.contains('.') && !w.eq_ignore_ascii_case("pi") && !self.vars.contains_key(w) {
                unknown.get_or_insert(w.to_string());
            }
            Ok(None)
        })
        .ok();
        match unknown {
            Some(w) if self.vars.is_empty() => m!("Nothing is called {}", w),
            Some(w) => m!("Nothing is called {}. There are: {}", w, self.vars.keys().cloned().collect::<Vec<_>>().join(", ")),
            None => m!("Not a calculation: {}", s),
        }
    }

    /// Goes through the names; what `f` returns replaces them. The second argument says that a bracket follows.
    fn words<'s>(&self, s: &'s str, mut f: impl FnMut(&'s str, bool) -> Result<Option<String>, Msg>) -> Result<String, Msg> {
        let mut out = String::new();
        let mut at = 0;
        while let Some(c) = s[at..].chars().next() {
            let rest = &s[at..];
            let n = rest.find(|c| !(word(c) || c == '.')).unwrap_or(rest.len());
            if c == '#' || n == 0 {
                let n = c.len_utf8() + if c == '#' { rest[1..].find(|c| !(word(c) || c == '.')).unwrap_or(rest.len() - 1) } else { 0 };
                out.push_str(&rest[..n]);
                at += n;
                continue;
            }
            let w = &rest[..n];
            let new = if c.is_ascii_digit() || c == '.' { None } else { f(w, rest[n..].trim_start().starts_with('('))? };
            out.push_str(new.as_deref().unwrap_or(w));
            at += n;
        }
        Ok(out)
    }

    /// Only numbers, operators and functions are left.
    fn plain(&self, s: &str) -> Result<String, Msg> {
        let s = self.words(s, |w, call| {
            if call {
                return Ok(None);
            }
            // `p.x` of a point; a label or tag of the same name has other anchors, too.
            let (name, axis) = match w.split_once('.') {
                Some((n, "x" | "X")) => (n, Some(0)),
                Some((n, "y" | "Y")) => (n, Some(1)),
                Some(_) => return Ok(None),
                None => (w, None),
            };
            let Some(v) = self.vars.get(name) else { return Ok(None) };
            let n = match (v, axis) {
                (Var::Num(n), None) => Some(*n),
                (Var::Text(t), None) => input::number(t),
                (Var::Text(t), Some(i)) => input::point(t, None).map(|p| if i == 0 { p.x } else { p.y }),
                _ => None,
            };
            n.map(|n| Some(format!("({n})"))).ok_or_else(|| m!("{} is “{}”, not a number", name, v))
        })?;
        Ok(refs::expand(self.doc, self.names, &s)?.unwrap_or(s))
    }

    /// The line with the values of all `{…}` in it. `{{` is a brace.
    pub fn fill(&self, line: &str) -> Result<String, Msg> {
        if !line.contains(['{', '}']) {
            return Ok(line.into());
        }
        let (mut out, mut at, mut quoted) = (String::new(), 0, false);
        while let Some(c) = line[at..].chars().next() {
            let rest = &line[at..];
            if rest.starts_with("{{") || rest.starts_with("}}") {
                out.push(c);
                at += 2;
            } else if c == '{' {
                let end = rest.find('}').ok_or_else(|| m!("A brace is not closed: {}. Doubled, it is just a brace", rest))?;
                let v = self.formatted(&rest[1..end])?;
                out += &if quoted { v.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n") } else { v };
                at += end + 1;
            } else {
                // Not the quote in \".
                let n = if quoted && c == '\\' { 1 + rest[1..].chars().next().map_or(0, char::len_utf8) } else { c.len_utf8() };
                quoted ^= c == '"';
                out.push_str(&rest[..n]);
                at += n;
            }
        }
        Ok(out)
    }

    /// `i*2`, `i:02` with zeros in front, `h/1000:.2` with two digits after the point, `h:,` as 1,820.
    fn formatted(&self, s: &str) -> Result<String, Msg> {
        let Some((what, how)) = s.rsplit_once(':') else { return Ok(self.value(s)?.to_string()) };
        let v = self.value(what)?;
        let bad = || m!("Not a form for a number: {}. Use 02, .1 or a comma", how);
        let Var::Num(n) = v else { return Err(m!("{} is “{}”, not a number", what, v)) };
        let (comma, form) = how.strip_prefix(',').map_or((false, how), |r| (true, r));
        let (width, digits) = match form.trim_end_matches(['f', 'd']).split_once('.') {
            Some((w, d)) => (w, Some(d.parse::<usize>().ok().filter(|d| *d < 10).ok_or_else(bad)?)),
            None => (form.trim_end_matches('d'), None),
        };
        let width = if width.is_empty() { 0 } else { width.parse::<usize>().ok().filter(|w| *w < 20 && width.starts_with('0')).ok_or_else(bad)? };
        let t = match digits {
            Some(d) => format!("{n:0width$.d$}"),
            None => format!("{:0>width$}", Var::Num(n).to_string()),
        };
        let t = if t.trim_start_matches(['-', '0', '.']).is_empty() { t.replace('-', "") } else { t };
        if !comma {
            return Ok(t);
        }
        let (whole, rest) = t.split_at(t.find('.').unwrap_or(t.len()));
        let (sign, whole) = whole.strip_prefix('-').map_or(("", whole), |w| ("-", w));
        let grouped: Vec<String> = whole.as_bytes().rchunks(3).rev().map(|c| String::from_utf8_lossy(c).into_owned()).collect();
        Ok(format!("{sign}{}{rest}", grouped.join(",")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shaku_core::{Kind, vec2};

    #[test]
    fn values_in_lines() {
        let mut d = Document::new();
        let id = d.add(Kind::Line { a: vec2(0., 0.), b: vec2(100., 40.) });
        let names = Names::from([("room".to_string(), vec![id])]);
        let vars: Vars = [
            ("w", Var::Num(910.0)),
            ("i", Var::Num(3.0)),
            ("third", Var::Num(1.0 / 3.0)),
            ("p", Var::Text("10,20".into())),
            ("t", Var::Text("say \"hi\"".into())),
            ("室", Var::Num(2.0)),
        ]
        .map(|(n, v)| (n.to_string(), v))
        .into();
        let s = Scope { doc: &d, names: &names, vars: &vars, cursor: None };
        for (a, b) in [
            ("LINE {w*2},0 {p}", "LINE 1820,0 10,20"),
            ("c{i}: CIRCLE {p.x+1},{p.y} {室}", "c3: CIRCLE 11,20 2"),
            ("{i:02} {w/1000:.2f} {w*2:,} {i:03d} {third:.1} {-w*2:,.1}", "03 0.91 1,820 003 0.3 -1,820.0"),
            ("{0.1+0.2} {third*3} {0-0} {-0.001:.1}", "0.3 1 0 0.0"),
            ("{room.r.x-w} {w-room.tr.y} {room.tr}", "-810 870 100,40"),
            ("TEXT 0,0 5 0 \"{t} \\\" {i}\"", "TEXT 0,0 5 0 \"say \\\"hi\\\" \\\" 3\""),
            ("{{i}} {max(i, 7, w/910)} {i%2} {round(w/300)}", "{i} 7 1 3"),
            ("{i, w} {atan2(1,1)}", "3,910 45"),
            ("no braces", "no braces"),
        ] {
            assert_eq!(s.fill(a).unwrap_or_else(|e| panic!("{a}: {e}")), b, "{a}");
        }
        for (a, e) in [
            ("{widht/2}", "Nothing is called widht. There are: i, p, t, third, w, 室"),
            ("{p*2}", "p is “10,20”, not a number"),
            ("{i", "A brace is not closed"),
            ("{}", "Not a calculation"),
            ("{i+}", "Not a calculation: i+"),
            ("{i:x}", "Not a form"),
            ("{t:02}", "not a number"),
            ("{XX.1}", "Nothing is called XX"),
        ] {
            let m = s.fill(a).unwrap_err().to_string();
            assert!(m.contains(e), "{a}: {m}");
        }
    }

    #[test]
    fn names_of_values() {
        assert_eq!(assignment("w = 3*910"), Some(("w", "3*910")));
        assert_eq!(assignment("w=\"a = b\""), Some(("w", "\"a = b\"")));
        for s in ["TEXT 0,0 5 0 \"a = b\"", "2w = 3", "= 3", "LINE 0,0 1,1"] {
            assert_eq!(assignment(s), None, "{s}");
        }
        assert_eq!(parts("0,max(1,2),\"a,b\"", |c| c == ','), ["0", "max(1,2)", "\"a,b\""]);
    }
}
