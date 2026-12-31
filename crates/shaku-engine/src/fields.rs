//! Values that objects of one type have in common, for changing many at once.
use crate::adjust::Value;
use shaku_core::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Text,
    Radius,
    Height,
    WidthFactor,
    Angle,
    Width,
    Scale,
    TextHeight,
    ArrowSize,
    Decimals,
    Factor,
    Prefix,
    Suffix,
    Tag,
    Value,
}

impl Field {
    pub const ALL: [Field; 15] = [
        Field::Tag,
        Field::Value,
        Field::Text,
        Field::Radius,
        Field::Height,
        Field::WidthFactor,
        Field::Angle,
        Field::Width,
        Field::Scale,
        Field::TextHeight,
        Field::ArrowSize,
        Field::Decimals,
        Field::Factor,
        Field::Prefix,
        Field::Suffix,
    ];

    /// The same labels as for a single object.
    pub fn label(self) -> &'static str {
        match self {
            Field::Text => "Text",
            Field::Radius => "Radius",
            Field::Height => "Height",
            Field::WidthFactor => "Width factor",
            Field::Angle => "Angle",
            Field::Width => "Width",
            Field::Scale => "Scale",
            Field::TextHeight => "Text height",
            Field::ArrowSize => "Arrow size",
            Field::Decimals => "Precision",
            Field::Factor => "Dim scale linear",
            Field::Prefix => "Dim prefix",
            Field::Suffix => "Dim suffix",
            Field::Tag => "Tag",
            Field::Value => "Value",
        }
    }

    pub fn get(self, k: &Kind) -> Option<Value> {
        use Field as F;
        let text = |s: &str| Some(Value::Text(s.into()));
        Some(Value::Num(match (k, self) {
            (Kind::Text(t), F::Text) => return text(&t.content),
            (Kind::Text(t), F::Height) => t.height,
            (Kind::Text(t), F::WidthFactor) => t.width,
            (Kind::Text(t), F::Angle) => t.rotation.to_degrees(),
            (Kind::Circle { r, .. } | Kind::Arc { r, .. }, F::Radius) => *r,
            (Kind::Polyline(p), F::Width) => p.width,
            (Kind::Dimension(d), _) => match self {
                F::Text => return text(d.text.as_deref().unwrap_or("<>")),
                F::TextHeight => d.style.text_height,
                F::ArrowSize => d.style.arrow_size,
                F::Decimals => d.style.decimals as f64,
                F::Factor => d.style.factor,
                F::Prefix => return text(&d.style.prefix),
                F::Suffix => return text(&d.style.suffix),
                _ => return None,
            },
            (Kind::Hatch(Hatch { fill: HatchFill::Pattern { angle, .. }, .. }), F::Angle) => angle.to_degrees(),
            (Kind::Hatch(Hatch { fill: HatchFill::Pattern { scale, .. }, .. }), F::Scale) => *scale,
            (Kind::Viewport(v), F::Scale) => v.scale,
            (Kind::Insert(i), F::Scale) => i.sx,
            (Kind::Insert(i), F::Angle) => i.rotation.to_degrees(),
            (Kind::Insert(i), F::Tag) => return text(i.attr("TAG")?),
            (Kind::Insert(i), F::Value) => return text(i.attr("VALUE")?),
            _ => return None,
        }))
    }

    /// Whether the object took the value.
    pub fn set(self, k: &mut Kind, v: &Value) -> bool {
        use Field as F;
        match (k, self, v) {
            (Kind::Text(t), F::Text, Value::Text(s)) => t.content = s.clone(),
            (Kind::Text(t), F::Height, Value::Num(n)) => t.height = *n,
            (Kind::Text(t), F::WidthFactor, Value::Num(n)) => t.width = *n,
            (Kind::Text(t), F::Angle, Value::Num(n)) => t.rotation = n.to_radians(),
            (Kind::Circle { r, .. } | Kind::Arc { r, .. }, F::Radius, Value::Num(n)) => *r = *n,
            (Kind::Polyline(p), F::Width, Value::Num(n)) => p.width = n.max(0.0),
            (Kind::Dimension(d), F::Text, Value::Text(s)) => d.text = Some(s.clone()).filter(|s| s != "<>" && !s.is_empty()),
            (Kind::Dimension(d), F::TextHeight, Value::Num(n)) => d.style.text_height = *n,
            (Kind::Dimension(d), F::ArrowSize, Value::Num(n)) => d.style.arrow_size = *n,
            (Kind::Dimension(d), F::Decimals, Value::Num(n)) => d.style.decimals = n.clamp(0.0, 8.0) as u8,
            (Kind::Dimension(d), F::Factor, Value::Num(n)) if *n > 0.0 => d.style.factor = *n,
            (Kind::Dimension(d), F::Prefix, Value::Text(s)) => d.style.prefix = s.clone(),
            (Kind::Dimension(d), F::Suffix, Value::Text(s)) => d.style.suffix = s.clone(),
            (Kind::Hatch(Hatch { fill: HatchFill::Pattern { angle, .. }, .. }), F::Angle, Value::Num(n)) => *angle = n.to_radians(),
            (Kind::Hatch(Hatch { fill: HatchFill::Pattern { scale, .. }, .. }), F::Scale, Value::Num(n)) => *scale = *n,
            (Kind::Viewport(v), F::Scale, Value::Num(n)) => v.scale = *n,
            // A mirrored block stays mirrored.
            (Kind::Insert(i), F::Scale, Value::Num(n)) if *n != 0.0 => (i.sx, i.sy) = (*n, n * i.sy.signum() * i.sx.signum()),
            (Kind::Insert(i), F::Angle, Value::Num(n)) => i.rotation = n.to_radians(),
            (Kind::Insert(i), F::Tag, Value::Text(s)) => i.set_attr("TAG", s.clone()),
            (Kind::Insert(i), F::Value, Value::Text(s)) => i.set_attr("VALUE", s.clone()),
            _ => return false,
        }
        true
    }
}

/// Fields that all the objects have; `None` where the values differ.
pub fn common(d: &Document, ids: &[Id]) -> Vec<(Field, Option<Value>)> {
    let kinds: Vec<&Kind> = ids.iter().filter_map(|i| d.get(*i)).map(|e| &e.kind).collect();
    let Some(first) = kinds.first() else { return vec![] };
    let mut out = vec![];
    for f in Field::ALL {
        let Some(v) = f.get(first) else { continue };
        let all: Option<Vec<Value>> = kinds.iter().map(|k| f.get(k)).collect();
        if let Some(all) = all {
            out.push((f, all.iter().all(|x| *x == v).then_some(v)));
        }
    }
    out
}

/// Give all of them the value. Returns how many changed.
pub fn set(d: &mut Document, ids: &[Id], f: Field, v: &Value) -> usize {
    let mut n = 0;
    for i in ids {
        let Some(e) = d.get(*i).filter(|e| d.is_editable(*i, e)) else { continue };
        let mut k = e.kind.clone();
        if f.set(&mut k, v) && k.is_valid() && k != e.kind {
            d.set_kind(*i, k);
            n += 1;
        }
    }
    n
}
