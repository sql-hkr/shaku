//! Points told by what is there instead of by numbers: `PB1.2` is the second pin of the device
//! PB1, `#12.mid` the middle of object 12, `door.tl@0,-5` five below the upper left corner of what
//! a script line labelled `door:` has drawn. `PB1.2.x` is one coordinate, for use in sums.
use crate::i18n::Msg;
use crate::{input, m};
use shaku_core::*;
use shaku_symbols::TAG;
use std::collections::HashMap;

/// Objects drawn by labelled lines of a script.
pub type Names = HashMap<String, Vec<Id>>;

pub fn sheet(doc: &Document) -> BBox {
    doc.settings().sheet()
}

/// Objects called `name`: a label, `#id`, or the tag of a device.
pub fn named(doc: &Document, names: &Names, name: &str) -> Vec<Id> {
    if let Some(i) = name.strip_prefix('#') {
        return i.parse().ok().filter(|i| doc.get(*i).is_some()).into_iter().collect();
    }
    if let Some(v) = names.get(name) {
        return v.iter().copied().filter(|i| doc.get(*i).is_some()).collect();
    }
    let tagged = |same: &dyn Fn(&str) -> bool| -> Vec<Id> {
        doc.iter().filter(|(_, e)| matches!(&e.kind, Kind::Insert(i) if i.attr(TAG).is_some_and(same))).map(|(i, _)| i).collect()
    };
    let v = tagged(&|t| t == name);
    if v.is_empty() { tagged(&|t| t.eq_ignore_ascii_case(name)) } else { v }
}

fn place(doc: &Document, names: &Names, name: &str, anchor: &str) -> Result<Vec2, Msg> {
    let anchor = anchor.to_lowercase();
    let corner = |b: BBox| {
        if b.is_empty() {
            return None;
        }
        let (c, a, z) = (b.center(), b.min, b.max);
        Some(match anchor.as_str() {
            "c" | "center" => c,
            "l" | "left" => vec2(a.x, c.y),
            "r" | "right" => vec2(z.x, c.y),
            "t" | "top" => vec2(c.x, z.y),
            "b" | "bottom" => vec2(c.x, a.y),
            "tl" => vec2(a.x, z.y),
            "tr" => z,
            "bl" => a,
            "br" => vec2(z.x, a.y),
            _ => return None,
        })
    };
    let bad = || m!("{} has no point “{}”. Points are c l r t b tl tr bl br, s e m of lines and arcs, and 1 2 … for pins", name, anchor);
    match name.to_lowercase().as_str() {
        "sheet" => return corner(sheet(doc)).ok_or_else(bad),
        "all" => return corner(doc.extents()).ok_or_else(bad),
        _ => {}
    }
    let ids = named(doc, names, name);
    let kinds: Vec<&Kind> = ids.iter().filter_map(|i| doc.get(*i)).map(|e| &e.kind).collect();
    if kinds.is_empty() {
        return Err(m!("Nothing is called {}", name));
    }
    let several = |what: &dyn Fn(&Kind) -> bool| {
        let v: Vec<String> = ids.iter().zip(&kinds).filter(|x| what(x.1)).map(|(i, k)| format!("#{i} ({})", input::fmt_point(doc.bbox_of(k).center()))).collect();
        m!("{} means several objects; use one of {}", name, v.join(", "))
    };
    if let Ok(n) = anchor.parse::<usize>() {
        let device = |k: &Kind| matches!(k, Kind::Insert(i) if !doc.pins_of(i).is_empty() && &*i.block != "JUNCTION");
        let mut found = kinds.iter().filter(|k| device(k));
        return match (found.next(), found.next()) {
            (Some(Kind::Insert(i)), None) => {
                let pins = doc.pins_of(i);
                pins.get(n.wrapping_sub(1)).copied().ok_or_else(|| m!("{} has {} pins", name, pins.len()))
            }
            (None, _) => Err(bad()),
            _ => Err(several(&device)),
        };
    }
    if let Some(p) = corner(kinds.iter().fold(BBox::EMPTY, |b, k| b.union(&doc.bbox_of(k)))) {
        return Ok(p);
    }
    let open = |k: &Kind| !k.curves().is_empty();
    let [k] = kinds[..] else { return Err(several(&open)) };
    let c = k.curves();
    match (anchor.as_str(), &c[..]) {
        ("s" | "start", [f, ..]) => Ok(f.start()),
        ("e" | "end", [.., l]) => Ok(l.end()),
        ("m" | "mid", _) if !c.is_empty() => {
            let mut left = c.iter().map(Curve::length).sum::<f64>() / 2.0;
            for x in &c {
                if left <= x.length() {
                    return Ok(x.point(left / x.length().max(1e-12)));
                }
                left -= x.length();
            }
            Ok(c[c.len() - 1].end())
        }
        _ => Err(bad()),
    }
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The word with all such points and coordinates as numbers; `None` if it has none.
pub fn expand(doc: &Document, names: &Names, s: &str) -> Result<Option<String>, Msg> {
    if !s.contains('.') || !s.contains(|c: char| c.is_alphabetic() || c == '#') {
        return Ok(None);
    }
    let mut out = String::new();
    let mut found = false;
    let mut at = 0;
    while let Some(c) = s[at..].chars().next() {
        let rest = &s[at..];
        let number = c.is_ascii_digit() || c == '.';
        if !(word(c) || number || c == '#') {
            out.push(c);
            at += c.len_utf8();
            continue;
        }
        let run = |s: &str, ok: &dyn Fn(char) -> bool| s.find(|c| !ok(c)).unwrap_or(s.len());
        if number {
            let n = run(rest, &|c| word(c) || c == '.');
            out.push_str(&rest[..n]);
            at += n;
            continue;
        }
        let head = c.len_utf8();
        let n = head + run(&rest[head..], &|c| word(c) || c == '-');
        let (name, after) = rest.split_at(n);
        let anchor = after.strip_prefix('.').map(|a| &a[..run(a, &word)]).filter(|a| !a.is_empty());
        let Some(anchor) = anchor else {
            // A function, or something else altogether.
            let n = head + run(&rest[head..], &word);
            out.push_str(&rest[..n]);
            at += n;
            continue;
        };
        let p = place(doc, names, name, anchor)?;
        found = true;
        at += n + 1 + anchor.len();
        let axis = |v: char| s[at..].strip_prefix(['.']).and_then(|r| r.strip_prefix([v, v.to_ascii_uppercase()])).is_some_and(|r| !r.starts_with(word));
        if axis('x') || axis('y') {
            out.push_str(&format!("({})", if axis('x') { p.x } else { p.y }));
            at += 2;
        } else if out.is_empty() && s[at..].starts_with('@') {
            let q = input::point(&s[at..], Some(p)).ok_or_else(|| m!("Not a point: {}", s))?;
            return Ok(Some(format!("{},{}", q.x, q.y)));
        } else if out.is_empty() && at == s.len() {
            return Ok(Some(format!("{},{}", p.x, p.y)));
        } else {
            return Err(m!("{} is a whole point; add .x or .y for one coordinate", &s[at - n - 1 - anchor.len()..at]));
        }
    }
    Ok(found.then_some(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_by_name() {
        let mut d = Document::new();
        let a = d.add(Kind::Line { a: vec2(0., 0.), b: vec2(10., 0.) });
        let b = d.add(Kind::Circle { c: vec2(50., 50.), r: 5. });
        let s = shaku_symbols::get("SEQ_A").unwrap();
        for (tag, x) in [("PB-1", 100.), ("MC1", 200.), ("MC1", 300.)] {
            shaku_symbols::schematic::place(&mut d, s, vec2(x, 0.), 0.0, 1.0, tag, "");
        }
        let names = Names::from([("both".to_string(), vec![a, b])]);
        let e = |s: &str| expand(&d, &names, s).map(|x| x.and_then(|x| input::point(&x, None)));
        for (s, p) in [
            ("#1.e", vec2(10., 0.)),
            ("#1.mid", vec2(5., 0.)),
            ("#2.c", vec2(50., 50.)),
            ("both.tr", vec2(55., 55.)),
            ("PB-1.2", vec2(105., 0.)),
            ("pb-1.1@0,-10", vec2(95., -10.)),
            ("#1.e@10<90", vec2(10., 10.)),
            ("PB-1.2.x-#1.e.x,2.5*2", vec2(95., 5.)),
            ("sqrt(#2.c.y+14),PB-1.1.y", vec2(8., 0.)),
            ("sheet.tr", vec2(420., 297.)),
        ] {
            assert_eq!(e(s).unwrap_or_else(|m| panic!("{s}: {m}")), Some(p), "{s}");
        }
        for s in ["1.5,2", "10,20", "END", "#1", "1.e3,5"] {
            assert_eq!(expand(&d, &names, s).unwrap(), None, "{s}");
        }
        assert!(e("MC1.1").unwrap_err().to_string().contains("#4 (200"));
        assert!(e("XX.1").unwrap_err().to_string().contains("XX"));
        assert!(e("PB-1.3").is_err() && e("#1.1").is_err() && e("#2.zz").is_err());
        assert!(e("#1.e,5").unwrap_err().to_string().contains("#1.e is a whole point"));
    }
}
