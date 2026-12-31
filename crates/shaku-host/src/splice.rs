//! Adds, changes and removes one entry in the settings of another program. Everything else in the
//! file stays as it is, letter for letter: comments, order, line breaks.
use serde_json::{Map, Value};
use std::ops::Range;

/// `None`: the file cannot be understood well enough to be changed.
type Maybe<T> = Option<T>;

// ---- JSON, with the comments and trailing commas some programs allow --------------------

struct Json<'a>(&'a [u8]);

struct Member {
    key: String,
    /// From the quote of the key to the end of the value.
    all: Range<usize>,
    value: Range<usize>,
}

impl Json<'_> {
    fn space(&self, mut i: usize) -> usize {
        loop {
            match self.0.get(i..) {
                Some([b' ' | b'\t' | b'\r' | b'\n', ..]) => i += 1,
                Some([0xEF, 0xBB, 0xBF, ..]) if i == 0 => i = 3,
                Some([b'/', b'/', ..]) => i += self.0[i..].iter().position(|b| *b == b'\n').unwrap_or(self.0.len() - i),
                Some([b'/', b'*', ..]) => i += self.0[i..].windows(2).skip(2).position(|w| w == b"*/").map_or(self.0.len() - i, |n| n + 4),
                _ => return i,
            }
        }
    }
    fn string(&self, i: usize) -> Maybe<usize> {
        let mut j = i + 1;
        while *self.0.get(j)? != b'"' {
            j += if self.0[j] == b'\\' { 2 } else { 1 };
        }
        (self.0.get(i) == Some(&b'"')).then_some(j + 1)
    }
    /// The end of the value that begins at `i`.
    fn value(&self, mut i: usize) -> Maybe<usize> {
        let mut depth = 0;
        loop {
            i = self.space(i);
            match *self.0.get(i)? {
                b'"' => i = self.string(i)?,
                b'{' | b'[' => {
                    depth += 1;
                    i += 1;
                }
                b'}' | b']' => {
                    depth -= 1;
                    i += 1;
                }
                b',' | b':' if depth > 0 => i += 1,
                b',' | b':' => return None,
                _ => i += self.0[i..].iter().position(|b| b",:]}/\"[{ \t\r\n".contains(b)).unwrap_or(self.0.len() - i).max(1),
            }
            if depth == 0 {
                return Some(i);
            }
            if depth < 0 {
                return None;
            }
        }
    }
    /// The members of the object at `i`, and where its closing bracket is.
    fn members(&self, i: usize) -> Maybe<(Vec<Member>, usize)> {
        (self.0.get(i) == Some(&b'{')).then_some(())?;
        let (mut v, mut i) = (vec![], self.space(i + 1));
        while *self.0.get(i)? != b'}' {
            let end = self.string(i)?;
            let key = serde_json::from_slice(&self.0[i..end]).ok()?;
            let colon = self.space(end);
            (self.0.get(colon) == Some(&b':')).then_some(())?;
            let from = self.space(colon + 1);
            let to = self.value(from)?;
            v.push(Member { key, all: i..to, value: from..to });
            i = self.space(to);
            match self.0.get(i)? {
                b',' => i = self.space(i + 1),
                b'}' => {}
                _ => return None,
            }
        }
        Some((v, i))
    }
}

/// Without comments and trailing commas.
fn parse(s: &str) -> Maybe<Value> {
    let (j, mut out, mut i) = (Json(s.as_bytes()), vec![], 0);
    if j.space(0) == s.len() {
        return Some(Value::Object(Map::new()));
    }
    while i < s.len() {
        i = j.space(i);
        let Some(&b) = s.as_bytes().get(i) else { break };
        let end = match b {
            b'"' => j.string(i)?,
            b',' if matches!(s.as_bytes().get(j.space(i + 1)), Some(b'}' | b']')) => {
                i += 1;
                continue;
            }
            _ => i + 1,
        };
        // Words that a comment or a blank kept apart must not grow together.
        if out.last().is_some_and(|l: &u8| l.is_ascii_alphanumeric()) && b.is_ascii_alphanumeric() && !s.as_bytes()[i - 1].is_ascii_alphanumeric() {
            out.push(b' ');
        }
        out.extend(&s.as_bytes()[i..end]);
        i = end;
    }
    serde_json::from_slice(&out).ok()
}

/// The entry `name` of the object `group`.
pub fn json_get(s: &str, group: &str, name: &str) -> Maybe<Option<Value>> {
    let v = parse(s)?;
    let all = v.as_object()?;
    match all.get(group) {
        None => Some(None),
        Some(g) => Some(g.as_object()?.get(name).cloned()),
    }
}

/// Put the entry there, or take it away.
pub fn json_set(s: &str, group: &str, name: &str, new: Option<&Value>) -> Maybe<String> {
    let mut wanted = parse(s)?;
    let groups = wanted.as_object_mut()?;
    match new {
        Some(n) => {
            groups.entry(group).or_insert_with(|| Value::Object(Map::new())).as_object_mut()?.insert(name.into(), n.clone());
        }
        None => {
            if let Some(g) = groups.get_mut(group) {
                g.as_object_mut()?.remove(name);
            }
        }
    }
    let nl = if s.contains("\r\n") { "\r\n" } else { "\n" };
    let j = Json(s.as_bytes());
    let root = j.space(0);
    let pretty = |v: &Value, indent: &str| serde_json::to_string_pretty(v).unwrap_or_default().replace('\n', &format!("{nl}{indent}"));
    let out = if root == s.len() {
        let Some(new) = new else { return Some(s.into()) };
        let start = if s.is_empty() || s.ends_with('\n') { String::new() } else { nl.into() };
        format!("{s}{start}{}{nl}", pretty(&serde_json::json!({ group: { name: new } }), ""))
    } else {
        let (top, _) = j.members(root)?;
        let found = top.iter().rev().find(|m| m.key == group);
        let inner = match found {
            Some(g) => Some((g.value.start, j.members(g.value.start)?.0)),
            None => None,
        };
        let old = inner.as_ref().and_then(|(_, v)| v.iter().rposition(|m| m.key == name));
        match (new, inner, old) {
            (None, Some((_, v)), Some(i)) => {
                let cut = match (v.get(i + 1), i.checked_sub(1).map(|p| &v[p])) {
                    (Some(next), _) => v[i].all.start..next.all.start,
                    (_, Some(before)) => before.all.end..v[i].all.end,
                    _ => {
                        // A comma may follow the only one.
                        let after = j.space(v[i].all.end);
                        v[i].all.start..if s.as_bytes().get(after) == Some(&b',') { after + 1 } else { v[i].all.end }
                    }
                };
                format!("{}{}", &s[..cut.start], &s[cut.end..])
            }
            (None, ..) => s.into(),
            (Some(new), Some((_, v)), Some(i)) => {
                let m = &v[i];
                format!("{}{}{}", &s[..m.value.start], pretty(new, indent(s, m.all.start).unwrap_or("")), &s[m.value.end..])
            }
            (Some(new), Some((at, v)), None) => insert(s, nl, at, &v, name, new, &pretty),
            (Some(new), None, _) => insert(s, nl, root, &top, group, &serde_json::json!({ name: new }), &pretty),
        }
    };
    // Rather nothing than something else.
    (parse(&out)? == wanted).then_some(out)
}

/// Blanks before `at`, if nothing else is before it on the line.
fn indent(s: &str, at: usize) -> Option<&str> {
    let from = s[..at].rfind('\n').map_or(0, |i| i + 1);
    let b = &s[from..at];
    b.chars().all(|c| c == ' ' || c == '\t').then_some(b)
}

fn insert(s: &str, nl: &str, object: usize, members: &[Member], key: &str, new: &Value, pretty: &impl Fn(&Value, &str) -> String) -> String {
    let key = Value::from(key);
    if let Some(first) = members.first() {
        let at = first.all.start;
        let (ind, gap) = match indent(s, at) {
            Some(i) => (i, format!("{nl}{i}")),
            None => ("", " ".into()),
        };
        return format!("{}{key}: {},{gap}{}", &s[..at], pretty(new, ind), &s[at..]);
    }
    let line = s[..object].rfind('\n').map_or(0, |i| i + 1);
    let outer: String = s[line..object].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let ind = format!("{outer}  ");
    let rest = &s[object + 1..];
    // An empty object may have its bracket on another line already.
    let close = if rest.trim_start().starts_with('}') { rest.trim_start() } else { rest };
    format!("{}{nl}{ind}{key}: {}{nl}{outer}{close}", &s[..=object], pretty(new, &ind))
}

// ---- TOML, as far as it takes -----------------------------------------------------------

#[derive(Debug, PartialEq)]
enum What {
    /// `[a.b]`
    Table(Vec<String>),
    /// The key, and where its value is.
    Entry(Vec<String>, Range<usize>),
    Nothing,
}

/// Names before `end`, and how far they reach.
fn names(s: &str, mut i: usize, end: char) -> Maybe<(Vec<String>, usize)> {
    let mut v = vec![];
    loop {
        i += s[i..].len() - s[i..].trim_start_matches([' ', '\t']).len();
        let rest = &s[i..];
        let n = match rest.chars().next()? {
            '"' => Json(s.as_bytes()).string(i)? - i,
            '\'' => rest[1..].find('\'')? + 2,
            _ => rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))?,
        };
        v.push(match rest.chars().next()? {
            '"' => serde_json::from_str(&rest[..n]).ok()?,
            '\'' => rest[1..n - 1].into(),
            _ if n > 0 => rest[..n].into(),
            _ => return None,
        });
        i += n;
        i += s[i..].len() - s[i..].trim_start_matches([' ', '\t']).len();
        match s[i..].chars().next()? {
            '.' => i += 1,
            c if c == end => return Some((v, i + 1)),
            _ => return None,
        }
    }
}

/// The statements of the file with their line breaks.
fn statements(s: &str) -> Maybe<Vec<(Range<usize>, What)>> {
    let mut out = vec![];
    let mut at = if s.starts_with('\u{feff}') { 3 } else { 0 };
    while at < s.len() {
        let line = s[at..].find('\n').map_or(s.len(), |n| at + n + 1);
        let from = at + s[at..].len() - s[at..].trim_start_matches([' ', '\t']).len();
        let (what, end) = match s[from..].chars().next() {
            None | Some('\n' | '\r' | '#') => (What::Nothing, line),
            Some('[') => {
                let many = s[from..].starts_with("[[");
                let (v, _) = names(s, from + 1 + many as usize, ']')?;
                (What::Table(v), line)
            }
            _ => {
                let (k, i) = names(s, from, '=')?;
                let from = i + s[i..].len() - s[i..].trim_start_matches([' ', '\t']).len();
                let to = toml_value(s, from)?;
                (What::Entry(k, from..to), s[to..].find('\n').map_or(s.len(), |n| to + n + 1))
            }
        };
        out.push((at..end, what));
        at = end;
    }
    Some(out)
}

/// The end of a value; arrays and texts may take several lines.
fn toml_value(s: &str, mut i: usize) -> Maybe<usize> {
    let mut depth = 0;
    loop {
        let rest = &s[i..];
        let Some(c) = rest.chars().next() else { return (depth == 0).then_some(i) };
        i += match c {
            '"' | '\'' if rest.starts_with(if c == '"' { "\"\"\"" } else { "'''" }) => {
                let mut j = 3;
                while !rest.get(j..)?.starts_with(&rest[..3]) {
                    let c = rest[j..].chars().next()?;
                    j += c.len_utf8();
                    if c == '\\' && rest.starts_with('"') {
                        j += rest[j..].chars().next()?.len_utf8();
                    }
                }
                // Up to two quotes may belong to the text.
                j + 3 + rest[j + 3..].chars().take(2).take_while(|x| *x == c).count()
            }
            '"' => Json(s.as_bytes()).string(i)? - i,
            '\'' => rest[1..].find('\'')? + 2,
            '#' if depth > 0 => rest.find('\n')?,
            '#' | '\n' | '\r' if depth == 0 => return Some(i - (s[..i].len() - s[..i].trim_end_matches([' ', '\t']).len())),
            '[' | '{' => {
                depth += 1;
                1
            }
            ']' | '}' => {
                depth -= 1;
                1
            }
            c => c.len_utf8(),
        };
        if depth < 0 {
            return None;
        }
    }
}

struct Section {
    /// Of the table and the tables below it.
    all: Vec<Range<usize>>,
    head: Range<usize>,
    entries: Vec<(String, Range<usize>, Range<usize>)>,
}

fn section(s: &str, group: &str, name: &str) -> Maybe<Option<Section>> {
    let mut table: Vec<String> = vec![];
    let mut out: Option<Section> = None;
    for (all, what) in statements(s)? {
        let own = |t: &[String]| t.len() >= 2 && t[0] == group && t[1] == name;
        match what {
            What::Table(t) => {
                if own(&t) {
                    match &mut out {
                        None if t.len() == 2 => out = Some(Section { all: vec![all.clone()], head: all, entries: vec![] }),
                        None => return None,
                        Some(o) => o.all.push(all),
                    }
                }
                table = t;
            }
            What::Entry(k, value) => {
                let full: Vec<String> = table.iter().chain(&k).cloned().collect();
                if table.len() < 2 && full[0] == group && (full.len() == 1 || full[1] == name) {
                    // Written another way: `mcp_servers.x = {…}`.
                    return None;
                }
                if own(&table)
                    && let Some(o) = &mut out
                {
                    let last = o.all.last_mut()?;
                    last.end = all.end;
                    if table.len() == 2 && k.len() == 1 {
                        o.entries.push((k[0].clone(), all, value));
                    }
                }
            }
            What::Nothing => {}
        }
    }
    Some(out)
}

/// The simple entries of the table `[group.name]`: texts and lists of texts.
pub fn toml_get(s: &str, group: &str, name: &str) -> Maybe<Option<Value>> {
    let read = |v: &str| {
        let v = v.trim();
        serde_json::from_str(v).ok().or_else(|| v.strip_prefix('\'')?.strip_suffix('\'').map(Value::from)).unwrap_or(Value::Null)
    };
    Some(section(s, group, name)?.map(|o| Value::Object(o.entries.iter().map(|(k, _, v)| (k.clone(), read(&s[v.clone()]))).collect())))
}

/// Set entries of the table `[group.name]`, making it if need be, or take the table away.
pub fn toml_set(s: &str, group: &str, name: &str, new: Option<&[(&str, Value)]>) -> Maybe<String> {
    let nl = if s.contains("\r\n") { "\r\n" } else { "\n" };
    let old = section(s, group, name)?;
    let out = match (new, old) {
        (None, None) => s.into(),
        (None, Some(o)) => {
            let mut t = s.to_string();
            for (i, r) in o.all.iter().enumerate().rev() {
                let mut from = r.start;
                // The blank line that was put before it.
                if i == 0 && s[..from].ends_with(&format!("{nl}{nl}")) && (r.end == s.len() || s[r.end..].starts_with(nl)) {
                    from -= nl.len();
                }
                t.replace_range(from..r.end, "");
            }
            t
        }
        (Some(new), Some(o)) => {
            let mut t = s.to_string();
            let mut edits: Vec<(Range<usize>, String)> = vec![];
            for (k, v) in new {
                match o.entries.iter().find(|e| e.0 == *k) {
                    Some(e) => edits.push((e.2.clone(), v.to_string())),
                    None => edits.push((o.head.end..o.head.end, format!("{}{k} = {v}{nl}", if s[o.head.clone()].ends_with('\n') { "" } else { nl }))),
                }
            }
            edits.sort_by_key(|e| e.0.start);
            edits.iter().rev().for_each(|(r, v)| t.replace_range(r.clone(), v));
            t
        }
        (Some(new), None) => {
            let gap = if s.trim().is_empty() || s.ends_with(&format!("{nl}{nl}")) { "" } else { nl };
            let end = if s.is_empty() || s.ends_with('\n') { "" } else { nl };
            let lines: String = new.iter().map(|(k, v)| format!("{k} = {v}{nl}")).collect();
            format!("{s}{end}{gap}[{group}.{name}]{nl}{lines}")
        }
    };
    let now = toml_get(&out, group, name)?;
    let right = match new {
        None => now.is_none(),
        Some(new) => now.is_some_and(|n| new.iter().all(|(k, v)| n.get(k) == Some(v))),
    };
    right.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn json_there_and_back() {
        let e = json!({"command": "/x y/\"shaku\"", "args": ["mcp", "--root", "C:\\図面"]});
        for s in [
            "{\n  \"a\": 1,\n  \"mcpServers\": {\n    \"other\": {\n      \"command\": \"x\"\n    }\n  },\n  \"z\": [1, 2]\n}\n",
            "{\"mcpServers\":{\"other\":{}},\"big\":12345678901234567890}",
            "// settings\n{\n\t/* one } */ \"mcpServers\": {\n\t\t// the first\n\t\t\"other\": { \"url\": \"http://a//b\", }, // last\n\t},\n}\n",
            "{\r\n  \"mcpServers\": {\r\n    \"a\": {}\r\n  }\r\n}\r\n",
        ] {
            let t = json_set(s, "mcpServers", "shaku", Some(&e)).unwrap_or_else(|| panic!("{s}"));
            assert_eq!(json_get(&t, "mcpServers", "shaku"), Some(Some(e.clone())), "{t}");
            assert!(json_get(&t, "mcpServers", if s.contains("other") { "other" } else { "a" }).unwrap().is_some());
            assert_eq!(s.contains("\r\n"), t.contains("\r\n"));
            assert_eq!(t.replace("\r\n", "").contains('\n'), s.replace("\r\n", "").contains('\n') || !s.contains("\r\n"));
            assert_eq!(json_set(&t, "mcpServers", "shaku", None).as_deref(), Some(s));
            // Changing it leaves the rest alone too.
            let u = json_set(&t, "mcpServers", "shaku", Some(&json!({"command": "y"}))).unwrap();
            assert_eq!(json_set(&u, "mcpServers", "shaku", None).as_deref(), Some(s));
        }
    }

    #[test]
    fn json_from_nothing() {
        for s in ["", "\n", "{}", "{ }", "{\n}\n", "{\"mcpServers\": {}}", "{\n  \"mcpServers\": {\n  }\n}", "{\n  // nothing yet\n}", "{\"a\": 1}", "\u{feff}{}"] {
            let t = json_set(s, "mcpServers", "shaku", Some(&json!({"command": "x"}))).unwrap_or_else(|| panic!("{s:?}"));
            assert!(json_get(&t, "mcpServers", "shaku").unwrap().is_some(), "{t}");
            assert_eq!(s.contains("nothing"), t.contains("nothing"));
            let back = json_set(&t, "mcpServers", "shaku", None).unwrap();
            assert_eq!(json_get(&back, "mcpServers", "shaku"), Some(None), "{back}");
        }
        assert_eq!(json_set("", "mcpServers", "shaku", Some(&json!({"command": "x"}))).unwrap(), "{\n  \"mcpServers\": {\n    \"shaku\": {\n      \"command\": \"x\"\n    }\n  }\n}\n");
        // The only one, with a comma after it.
        assert_eq!(json_set("{\"m\": {\"shaku\": 1,}}", "m", "shaku", None).unwrap(), "{\"m\": {}}");
    }

    #[test]
    fn json_that_is_none_is_left_alone() {
        for s in ["{", "{\"a\" 1}", "[1]", "{\"mcpServers\": 3}", "{\"mcpServers\": {\"x\": }}", "hello", "{} {}", "{\"a\": \"", "{\"a\": 1 \"b\": 2}", "/*"] {
            assert!(json_set(s, "mcpServers", "shaku", Some(&json!({}))).is_none(), "{s}");
        }
    }

    #[test]
    fn toml_there_and_back() {
        let e = [("command", json!("C:\\Program Files\\shaku.exe")), ("args", json!(["mcp", "--root", "/図面 \"1\""]))];
        for s in [
            "",
            "model = \"x\"\n",
            "model = \"x\"\n\n[mcp_servers.other]\ncommand = 'a'\nargs = [\n  \"[mcp_servers.shaku]\", # not it\n  ['b'],\n]\n\n[projects.\"/a.b\"]\ntrust_level = \"trusted\"\n",
            "note = \"\"\"\n[mcp_servers.shaku]\n\\\"\"\"\"\n[[list]]\na = { b = 1 }\n",
            "a = 1\r\n[t]\r\nb = 2\r\n",
        ] {
            let t = toml_set(s, "mcp_servers", "shaku", Some(&e)).unwrap_or_else(|| panic!("{s}"));
            assert!(t.starts_with(s));
            assert_eq!(toml_get(&t, "mcp_servers", "shaku").unwrap().unwrap(), json!({"command": e[0].1, "args": e[1].1}));
            assert_eq!(toml_set(&t, "mcp_servers", "shaku", None).as_deref(), Some(s));
        }
        // What somebody has added to it stays, and goes with it.
        let s = "a = 1\n\n[mcp_servers.shaku]\ncommand = 'old' # here\nstartup_timeout_sec = 20\n\n[mcp_servers.shaku.tools.save]\napproval_mode = \"prompt\"\n\n# about b\n[b]\nc = 1\n";
        let t = toml_set(s, "mcp_servers", "shaku", Some(&e)).unwrap();
        assert!(t.contains("shaku.exe\" # here\nstartup_timeout_sec = 20") && t.contains("approval_mode"), "{t}");
        let t = toml_set(&t, "mcp_servers", "shaku", None).unwrap();
        assert!(!t.contains("shaku") && !t.contains("approval") && t.starts_with("a = 1\n") && t.ends_with("# about b\n[b]\nc = 1\n"), "{t}");
    }

    #[test]
    fn toml_written_another_way_is_left_alone() {
        for s in ["mcp_servers = { a = {} }\n", "[mcp_servers]\nshaku = { command = 'x' }\n", "mcp_servers.shaku.command = 'x'\n", "a = [\n", "a = \"x\n", "what is this\n"] {
            assert!(toml_set(s, "mcp_servers", "shaku", Some(&[])).is_none(), "{s}");
        }
        assert!(toml_set("[mcp_servers]\nother = { command = 'x' }\n", "mcp_servers", "shaku", Some(&[("command", json!("y"))])).is_some());
    }
}
