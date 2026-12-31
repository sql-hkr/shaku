//! The native format: versioned JSON, nothing is lost.
use crate::{Error, Report};
use serde::{Deserialize, Serialize};
use shaku_core::*;
use std::collections::BTreeMap;

const VERSION: u32 = 4;

/// Drawings that need nothing newer say 1, so that older programs open them.
fn version(doc: &Document) -> u32 {
    let inner = || doc.tables().blocks.values().flat_map(|b| &b.entities);
    let latest = |e: &Entity| match &e.kind {
        Kind::Ray { .. } => true,
        Kind::Hatch(h) => h.fill == HatchFill::Mask,
        Kind::Text(t) => t.tag.is_some() || t.font.is_some(),
        Kind::Dimension(d) => matches!(d.kind, DimKind::ArcLength { .. } | DimKind::Ordinate { .. }),
        _ => false,
    };
    let t = doc.tables();
    if !t.layer_states.is_empty() || !t.views.is_empty() || t.blocks.values().any(|b| b.source.is_some()) {
        return 4;
    }
    if doc.everywhere().map(|x| x.2.as_ref()).chain(inner()).any(|e| e.props.group.is_some() || latest(e)) {
        return 4;
    }
    if !doc.tables().layouts.is_empty() {
        return 3;
    }
    let newer = |e: &Entity| match &e.kind {
        Kind::Image(_) => true,
        Kind::Dimension(d) => !d.style.is_plain(),
        _ => false,
    };
    if !doc.settings().dim.is_plain() || doc.iter().map(|(_, e)| e.as_ref()).chain(inner()).any(newer) { 2 } else { 1 }
}

#[derive(Serialize)]
struct FileOut<'a> {
    format: &'static str,
    version: u32,
    tables: &'a Tables,
    entities: Vec<&'a Entity>,
    /// Those of the layouts.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    sheets: BTreeMap<Space, Vec<&'a Entity>>,
    /// Where one was.
    #[serde(skip_serializing_if = "is_model")]
    space: Space,
}

#[derive(Deserialize)]
struct FileIn {
    format: String,
    version: u32,
    tables: Tables,
    entities: Vec<Entity>,
    #[serde(default)]
    sheets: BTreeMap<Space, Vec<Entity>>,
    #[serde(default)]
    space: Space,
}

fn is_model(s: &Space) -> bool {
    *s == MODEL
}

pub fn write(doc: &Document) -> Result<Vec<u8>, Error> {
    let space = doc.space();
    let doc = &doc.view(MODEL);
    // Files of images that are gone stay behind.
    let used = doc.used_pictures();
    let trimmed = (used != doc.tables().pictures).then(|| {
        let mut t = doc.tables().clone();
        t.pictures = used;
        t
    });
    let f = FileOut {
        format: "shaku",
        version: version(doc),
        tables: trimmed.as_ref().unwrap_or(doc.tables()),
        entities: doc.iter().map(|(_, e)| e.as_ref()).collect(),
        sheets: doc.tables().layouts.iter().map(|l| (l.id, doc.iter_in(l.id).map(|(_, e)| e.as_ref()).collect())).collect(),
        space,
    };
    serde_json::to_vec(&f).map_err(|e| Error::Format(e.to_string()))
}

pub fn read(data: &[u8]) -> Result<(Document, Report), Error> {
    let f: FileIn = serde_json::from_slice(data).map_err(|e| Error::Format(format!("not a Shaku drawing: {e}")))?;
    if f.format != "shaku" || f.version > VERSION {
        return Err(Error::Format(format!("unsupported version {} of {}", f.version, f.format)));
    }
    let mut ids = std::collections::BTreeSet::from([MODEL]);
    if !f.tables.layouts.iter().all(|l| ids.insert(l.id)) || !f.sheets.keys().all(|s| ids.contains(s)) {
        return Err(Error::Format("two layouts with one number, or objects of none".into()));
    }
    let mut doc = Document::new();
    *doc.tables_mut() = f.tables;
    for (space, all) in std::iter::once((MODEL, f.entities)).chain(f.sheets) {
        doc.switch(space);
        for e in all {
            doc.insert(e);
        }
    }
    doc.switch(f.space);
    if doc.space() != f.space {
        doc.switch(MODEL);
    }
    Ok((doc, Report::default()))
}
