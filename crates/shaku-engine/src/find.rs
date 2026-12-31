//! Finding and replacing text: in texts, attributes and the texts of dimensions.
use shaku_core::*;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Text,
    Dimension,
    /// Attribute by its number in the block reference.
    Attribute(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub id: Id,
    pub place: Place,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// In the order of the drawing.
    pub hits: Vec<Hit>,
    /// On layers that are locked or hidden.
    pub locked: usize,
    /// Inside of block definitions.
    pub blocks: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Search {
    pub what: String,
    /// Capital and small letters count as different.
    pub exact: bool,
}

impl Search {
    /// Where it occurs, as byte ranges.
    fn ranges(&self, s: &str) -> Vec<(usize, usize)> {
        let what: Vec<char> = self.what.chars().collect();
        if what.is_empty() {
            return vec![];
        }
        let same = |a: char, b: char| a == b || (!self.exact && a.to_lowercase().eq(b.to_lowercase()));
        let c: Vec<(usize, char)> = s.char_indices().collect();
        let (mut out, mut i) = (vec![], 0);
        while i + what.len() <= c.len() {
            if (0..what.len()).all(|k| same(c[i + k].1, what[k])) {
                let end = c.get(i + what.len()).map_or(s.len(), |e| e.0);
                out.push((c[i].0, end));
                i += what.len();
            } else {
                i += 1;
            }
        }
        out
    }

    pub fn is_in(&self, s: &str) -> bool {
        !self.ranges(s).is_empty()
    }

    fn replace(&self, s: &str, with: &str) -> String {
        let (mut out, mut at) = (String::new(), 0);
        for (a, b) in self.ranges(s) {
            out += &s[at..a];
            out += with;
            at = b;
        }
        out + &s[at..]
    }
}

fn texts(k: &Kind) -> Vec<(Place, &str)> {
    match k {
        Kind::Text(t) => vec![(Place::Text, &t.content)],
        Kind::Dimension(d) => d.text.iter().map(|t| (Place::Dimension, t.as_str())).collect(),
        Kind::Insert(i) => i.attrs.iter().enumerate().map(|(n, a)| (Place::Attribute(n), a.1.as_str())).collect(),
        _ => vec![],
    }
}

/// In the whole drawing, or among the objects of `only`.
pub fn find(d: &Document, s: &Search, only: Option<&BTreeSet<Id>>) -> Found {
    let mut out = Found::default();
    for (id, e) in d.iter().filter(|(i, _)| only.is_none_or(|o| o.contains(i))) {
        for (place, t) in texts(&e.kind).into_iter().filter(|t| s.is_in(t.1)) {
            if d.is_editable(id, e) {
                out.hits.push(Hit { id, place, text: t.into() });
            } else {
                out.locked += 1;
            }
        }
    }
    if only.is_none() {
        out.blocks = d.tables().blocks.values().flat_map(|b| &b.entities).flat_map(|e| texts(&e.kind)).filter(|t| s.is_in(t.1)).count();
    }
    out
}

/// Replace all in the places found. Returns how many places changed.
pub fn replace(d: &mut Document, s: &Search, with: &str, hits: &[Hit]) -> usize {
    let mut n = 0;
    for h in hits {
        let Some(mut e) = d.get(h.id).map(|e| (**e).clone()) else { continue };
        let slot = match (&mut e.kind, &h.place) {
            (Kind::Text(t), Place::Text) => Some(&mut t.content),
            (Kind::Dimension(x), Place::Dimension) => x.text.as_mut(),
            (Kind::Insert(i), Place::Attribute(k)) => i.attrs.get_mut(*k).map(|a| &mut a.1),
            _ => None,
        };
        let Some(t) = slot else { continue };
        let new = s.replace(t, with);
        // A text without letters cannot be seen or picked any more.
        if new == *t || (h.place == Place::Text && new.trim().is_empty()) {
            continue;
        }
        *t = new;
        d.replace(h.id, e);
        n += 1;
    }
    n
}
