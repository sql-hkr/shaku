//! Choosing objects by what they are.
use crate::{Msg, Session, m};
use shaku_core::*;

/// Object types: the word for scripts and the label.
pub const KINDS: [(&str, &str); 14] = [
    ("LINE", "Line"),
    ("CIRCLE", "Circle"),
    ("ARC", "Arc"),
    ("ELLIPSE", "Ellipse"),
    ("POLYLINE", "Polyline"),
    ("SPLINE", "Spline"),
    ("POINT", "Point"),
    ("TEXT", "Text"),
    ("DIMENSION", "Dimension"),
    ("HATCH", "Hatch"),
    ("INSERT", "Block"),
    ("IMAGE", "Image"),
    ("VIEWPORT", "Viewport"),
    ("XLINE", "Construction line"),
];

/// Place in [`KINDS`].
pub fn kind_of(k: &Kind) -> usize {
    match k {
        Kind::Line { .. } => 0,
        Kind::Ray { .. } => 13,
        Kind::Circle { .. } => 1,
        Kind::Arc { .. } => 2,
        Kind::Ellipse { .. } => 3,
        Kind::Polyline(_) => 4,
        Kind::Spline(_) => 5,
        Kind::Point { .. } => 6,
        Kind::Text(_) => 7,
        Kind::Dimension(_) => 8,
        Kind::Hatch(_) => 9,
        Kind::Insert(_) => 10,
        Kind::Image(_) => 11,
        Kind::Viewport(_) => 12,
    }
}

/// All conditions that are given have to hold; of the types, one is enough.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub kinds: Vec<usize>,
    pub layer: Option<LayerId>,
    pub color: Option<Color>,
    pub linetype: Option<LinetypeRef>,
    pub weight: Option<Option<u16>>,
    pub height: Option<f64>,
    pub block: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum How {
    #[default]
    New,
    Add,
    Remove,
}

impl Filter {
    pub fn matches(&self, e: &Entity) -> bool {
        let p = &e.props;
        (self.kinds.is_empty() || self.kinds.contains(&kind_of(&e.kind)))
            && self.layer.is_none_or(|l| l == p.layer)
            && self.color.is_none_or(|c| c == p.color)
            && self.linetype.as_ref().is_none_or(|l| *l == p.linetype)
            && self.weight.is_none_or(|w| w == p.weight)
            && self.height.is_none_or(|h| matches!(&e.kind, Kind::Text(t) if (t.height - h).abs() < 1e-6 * h.abs().max(1.0)))
            && self.block.as_ref().is_none_or(|b| matches!(&e.kind, Kind::Insert(i) if i.block.eq_ignore_ascii_case(b)))
    }

    /// Objects that can be seen and changed.
    pub fn find(&self, d: &Document) -> Vec<Id> {
        d.iter().filter(|(i, e)| d.is_editable(*i, e) && self.matches(e)).map(|(i, _)| i).collect()
    }
}

/// Everything of the same type on the same layer as one of `ids`; blocks also need the same name.
pub fn similar(d: &Document, ids: impl IntoIterator<Item = Id>) -> Vec<Id> {
    let mut like: Vec<Filter> = vec![];
    for e in ids.into_iter().filter_map(|i| d.get(i)) {
        let block = if let Kind::Insert(i) = &e.kind { Some(i.block.to_string()) } else { None };
        let f = Filter { kinds: vec![kind_of(&e.kind)], layer: Some(e.props.layer), block, ..Filter::default() };
        if !like.contains(&f) {
            like.push(f);
        }
    }
    d.iter().filter(|(i, e)| d.is_editable(*i, e) && like.iter().any(|f| f.matches(e))).map(|(i, _)| i).collect()
}

/// Everything that is not in `ids`.
pub fn others(d: &Document, ids: &std::collections::BTreeSet<Id>) -> Vec<Id> {
    d.iter().filter(|(i, e)| d.is_editable(*i, e) && !ids.contains(i)).map(|(i, _)| i).collect()
}

impl Session {
    pub fn select_by(&mut self, f: &Filter, how: How) -> usize {
        let ids = f.find(&self.doc);
        if how == How::New {
            self.selection.clear();
        }
        self.toggle(&ids, how != How::Remove);
        self.info(selected(self.selection.len()));
        ids.len()
    }
}

pub fn selected(n: usize) -> Msg {
    m!("Selected {}", n)
}
