//! Symbols in files that only keep lines and texts.
use crate::*;
use shaku_core::near::Near;
use std::collections::HashMap;

/// A text with the box in which it is looked for.
type Placed = (BBox, (Id, Text));

/// Give symbols their connection points, variable texts and "by block" colours
/// back, when a block has both the name and the shape of a library symbol. Texts
/// lying exactly where a symbol writes its own become its values again.
pub fn restore(doc: &mut Document) {
    let mut plain: Vec<Arc<str>> = vec![];
    let mut pins: Vec<(Arc<str>, Vec<Vec2>)> = vec![];
    for (n, b) in &doc.tables().blocks {
        let Some(s) = get(n).filter(|_| b.pins.is_empty()) else { continue };
        let ours = s.block();
        if b.attdefs.is_empty() && same_shape(b, &ours) {
            plain.push(n.clone());
        } else if !b.attdefs.is_empty() {
            pins.push((n.clone(), ours.pins));
        }
    }
    for (n, p) in pins {
        if let Some(b) = doc.tables_mut().blocks.get_mut(&n) {
            Arc::make_mut(b).pins = p;
        }
    }
    if plain.is_empty() {
        return;
    }
    for n in &plain {
        let sxf = doc.tables().blocks[n].sxf;
        let b = Block { sxf, ..get(n).expect("checked above").block() };
        doc.tables_mut().blocks.insert(n.clone(), Arc::new(b));
    }
    let at = doc.space();
    for s in doc.all_spaces() {
        doc.switch(s);
        values(doc, &plain);
    }
    doc.switch(at);
}

/// Texts of the symbols on one sheet.
fn values(doc: &mut Document, plain: &[Arc<str>]) {
    // Each text with everything it can reach.
    let mut texts: HashMap<LayerId, Vec<Placed>> = HashMap::new();
    for (id, e) in doc.iter() {
        if let Kind::Text(t) = &e.kind {
            let b = BBox::new(t.pos, t.pos).grow(t.line_width(&t.content));
            texts.entry(e.props.layer).or_default().push((b, (id, t.clone())));
        }
    }
    let texts: HashMap<LayerId, Near<(Id, Text)>> = texts.into_iter().map(|(l, v)| (l, Near::new(v))).collect();
    let inserts: Vec<Id> = doc.iter().filter(|(_, e)| matches!(&e.kind, Kind::Insert(i) if plain.contains(&i.block))).map(|(i, _)| i).collect();
    for id in inserts {
        let Some(e) = doc.get(id).cloned() else { continue };
        let (Kind::Insert(i), Some(near)) = (&e.kind, texts.get(&e.props.layer)) else { continue };
        let mut i = i.clone();
        let block = doc.tables().blocks[&i.block].clone();
        for a in &block.attdefs {
            let one = Block { base: block.base, attdefs: vec![a.clone()], ..Block::default() };
            let reach = i.sx.abs().max(i.sy.abs()) * (a.text.pos.len() + a.text.height * 2.0);
            let found = near.at(&BBox::new(i.pos, i.pos).grow(reach)).find(|(id, t)| {
                // Taken by another symbol.
                if doc.get(*id).is_none() || i.pos.dist(t.pos) > reach + t.line_width(&t.content) {
                    return false;
                }
                let mut j = Insert { attrs: vec![], ..i.clone() };
                j.set_attr(&a.tag, t.content.clone());
                let want = document::attr_texts(&one, &j).pop().map(|w| w.split_lines(t.cell));
                let Some([w]) = want.as_deref() else { return false };
                let have = t.split_lines(t.cell);
                let [h] = &have[..] else { return false };
                let tol = w.height * 0.02;
                w.pos.near(h.pos, tol) && (w.height - h.height).abs() < tol && geom::signed_angle(w.rotation - h.rotation).abs() < 1e-3
            });
            if let Some((text, t)) = found {
                i.set_attr(&a.tag, t.content.clone());
                doc.remove(*text);
            }
        }
        if !i.attrs.is_empty() {
            doc.set_kind(id, Kind::Insert(i));
        }
    }
}

/// The same lines, areas and texts, however they are cut into pieces.
fn same_shape(a: &Block, b: &Block) -> bool {
    let sum = |x: &Block| {
        let (mut frame, mut length, mut words) = (BBox::EMPTY, 0.0, vec![]);
        for e in &x.entities {
            match &e.kind {
                Kind::Text(t) => words.push(t.content.clone()),
                Kind::Hatch(_) => frame = frame.union(&e.kind.bbox()),
                k => {
                    frame = frame.union(&k.bbox());
                    length += k.curves().iter().map(|c| c.length()).sum::<f64>();
                }
            }
        }
        words.sort();
        let base = x.base;
        (frame.min - base, frame.max - base, length, words)
    };
    let (a, b) = (sum(a), sum(b));
    a.0.near(b.0, 0.02) && a.1.near(b.1, 0.02) && (a.2 - b.2).abs() <= 0.02 + b.2 * 1e-3 && a.3 == b.3
}
