use super::draw::positive;
use crate::io::*;
use crate::{input, m};
use shaku_core::*;
use shaku_symbols::schematic;

/// Where the point of a text is in it.
fn justify(k: &str) -> (HAlign, VAlign) {
    let h = if k.ends_with('L') { HAlign::Left } else if k.ends_with('R') { HAlign::Right } else { HAlign::Center };
    let v = match (k.len(), &k[..1]) {
        (_, "M") => VAlign::Middle,
        (2, "T") => VAlign::Top,
        (2, "B") => VAlign::Bottom,
        _ => VAlign::Baseline,
    };
    (h, v)
}

const NINE: &[&str] = &["TL", "TC", "TR", "ML", "MC", "MR", "BL", "BC", "BR"];

fn nine<'i, 'a>(ask: Asking<'i, 'a>) -> Asking<'i, 'a> {
    ask.key("TL", "Top left")
        .key("TC", "Top center")
        .key("TR", "Top right")
        .key("ML", "Middle left")
        .key("MC", "Middle center")
        .key("MR", "Middle right")
        .key("BL", "Bottom left")
        .key("BC", "Bottom center")
        .key("BR", "Bottom right")
}

pub fn ask_justify(io: &mut Io) -> Res<(HAlign, VAlign)> {
    let ask = io.ask(Want::Key, m!("Justification")).key("L", "Left").key("C", "Center").key("R", "Right").key("M", "Middle");
    let Input::Key(k) = nine(ask).get()? else { return Err(Stop::Need) };
    Ok(justify(k))
}

/// Where texts are held while they grow; `None` is the point each of them has.
pub fn ask_base(io: &mut Io) -> Res<Option<(HAlign, VAlign)>> {
    let ask = io.ask(Want::Key, m!("Base point for scaling")).key("E", "Existing").key("L", "Left").key("C", "Center").key("M", "Middle").key("R", "Right");
    Ok(match nine(ask).default("E".into()).get()? {
        Input::Key(k) if k != "E" => Some(justify(k)),
        _ => None,
    })
}

/// Lines of text in a box, broken at its width.
pub fn mtext(io: &mut Io) -> Res {
    let s = io.doc.settings();
    let (mut height, mut rotation, mut place) = (s.text_height * s.scale, 0.0, "TL");
    let a = io.point(m!("Specify first corner"))?;
    let b = loop {
        let ask = io.ask(Want::Point, m!("Specify opposite corner")).key("H", "Height").key("J", "Justify").key("R", "Rotation").key("W", "Width").quiet(NINE);
        match ask.base(a).rubber(Rubber::Rect).get()? {
            Input::Point(b) => break b,
            Input::Key("H") => height = positive(io.num(m!("Specify height"), height)?)?,
            Input::Key("R") => rotation = io.angle(m!("Specify rotation angle of text"), 0.0, Some(a))?,
            // 0 leaves the lines as they are.
            Input::Key("W") => break a + vec2(io.ask(Want::Num, m!("Specify width")).base(a).num(0.0)?.max(0.0), 0.0),
            Input::Key("J") => {
                if let Input::Key(k) = nine(io.ask(Want::Key, m!("Justification"))).default(place.into()).get()? {
                    place = k;
                }
            }
            Input::Key(k) => place = k,
            _ => {}
        }
    };
    let (halign, valign) = justify(place);
    let x = BBox::new(a, b);
    let pos = vec2(
        match halign {
            HAlign::Left => x.min.x,
            HAlign::Center => x.center().x,
            HAlign::Right => x.max.x,
        },
        match valign {
            VAlign::Top => x.max.y,
            VAlign::Middle => x.center().y,
            _ => x.min.y,
        },
    );
    let mut lines: Vec<String> = vec![];
    let mut id = None;
    loop {
        let s = io.text(m!("Enter text"), "")?;
        if s.is_empty() {
            return Ok(());
        }
        lines.push(s.replace("\\P", "\n"));
        let t = Text { rotation, halign, valign, ..Text::new(pos, height, lines.join("\n")) };
        let kind = Kind::Text(Text { content: t.wrapped(x.max.x - x.min.x), ..t });
        if !kind.is_valid() {
            continue;
        }
        match id {
            Some(i) => io.doc.set_kind(i, kind),
            None => id = Some(io.doc.add(kind)),
        }
        io.keep();
    }
}

pub fn text(io: &mut Io) -> Res {
    let (mut h, mut v) = (HAlign::Left, VAlign::Baseline);
    let pos = loop {
        match io.ask(Want::Point, m!("Specify start point of text")).key("J", "Justify").quiet(NINE).rubber(Rubber::None).get()? {
            Input::Point(p) => break p,
            Input::Key("J") => (h, v) = ask_justify(io)?,
            Input::Key(k) => (h, v) = justify(k),
            _ => {}
        }
    };
    let s = io.doc.settings();
    let height = positive(io.num(m!("Specify height"), s.text_height * s.scale)?)?;
    let rotation = io.angle(m!("Specify rotation angle of text"), 0.0, Some(pos))?;
    let content = io.text(m!("Enter text"), "")?;
    if content.trim().is_empty() {
        return Ok(());
    }
    io.doc.add(Kind::Text(Text { rotation, halign: h, valign: v, ..Text::new(pos, height, content.replace("\\P", "\n")) }));
    Ok(())
}

/// TABLE: rows typed as texts, because a cell at a time would be many answers.
pub fn table(io: &mut Io) -> Res {
    let s = io.doc.settings();
    // A row is 2.4 times as high as its text.
    let (mut height, mut widths) = (s.text_height * s.scale * 2.4, vec![]);
    let at = loop {
        match io.ask(Want::Point, m!("Specify insertion point")).key("W", "Width").key("H", "Height").get()? {
            Input::Point(p) => break p,
            Input::Key("H") => height = positive(io.num(m!("Specify row height"), height)?)?,
            _ => {
                let list = io.text(m!("Column widths, separated by commas"), "")?;
                widths = list.split(',').map(|w| input::number(w.trim()).filter(|w| *w > 0.0)).collect::<Option<Vec<f64>>>().unwrap_or_default();
                if widths.is_empty() {
                    return Err(Stop::Fail(m!("Not a number: {}", list)));
                }
            }
        }
    };
    let mut rows: Vec<Vec<String>> = vec![];
    loop {
        let row = io.text(m!("Row {}: cells separated by | (Enter: done)", rows.len() + 1), "")?;
        if row.is_empty() {
            break;
        }
        rows.push(row.split('|').map(|c| c.trim().to_string()).collect());
    }
    let k = height / 6.0;
    // Columns without a width take what their texts need.
    let need = |c: usize| rows.iter().filter_map(|r| r.get(c)).map(|t| Text::new(at, 2.5, t.as_str()).line_width(t) + 3.0).fold(8.0, f64::max);
    let n = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let widths: Vec<f64> = (0..n).map(|c| widths.get(c).map_or_else(|| need(c), |w| w / k)).collect();
    if n > 0 {
        for kind in schematic::table(at, k, &widths, &rows, true) {
            io.doc.add(kind);
        }
    }
    Ok(())
}

pub fn edit_text(io: &mut Io) -> Res {
    let texts = |e: &Entity| matches!(e.kind, Kind::Text(_) | Kind::Dimension(_) | Kind::Insert(_));
    let (id, _) = io.ask(Want::Pick, m!("Select text, dimension or symbol")).filter(texts).still().pick()?;
    let Some(e) = io.doc.get(id).cloned() else { return Ok(()) };
    let kind = match &e.kind {
        Kind::Text(t) => {
            let s = io.text(m!("Enter text"), &t.content)?;
            Kind::Text(Text { content: s.replace("\\P", "\n"), ..t.clone() })
        }
        Kind::Dimension(d) => {
            let s = io.text(m!("Dimension text (<> is the measured value)"), d.text.as_deref().unwrap_or("<>"))?;
            Kind::Dimension(Box::new(Dimension { text: Some(s).filter(|s| s != "<>"), ..(**d).clone() }))
        }
        Kind::Insert(i) => {
            let mut i = i.clone();
            let defs = io.doc.tables().blocks.get(&i.block).map(|b| b.attdefs.clone()).unwrap_or_default();
            if defs.is_empty() {
                return Err(Stop::Fail(m!("It has no texts to edit")));
            }
            for a in defs {
                let old = i.attr(&a.tag).unwrap_or(&a.text.content).to_string();
                let new = io.text(m!("Value of {} (- clears it)", a.tag), &old)?;
                i.set_attr(&a.tag, if new == "-" { String::new() } else { new });
            }
            Kind::Insert(i)
        }
        _ => return Ok(()),
    };
    if !kind.is_valid() {
        return Err(Stop::Fail(m!("The text must not be empty")));
    }
    io.doc.set_kind(id, kind);
    Ok(())
}

pub fn add_dim(io: &mut Io, d: Dimension) -> Id {
    io.doc.add(Kind::Dimension(Box::new(d)))
}

fn feet(io: &mut Io) -> Res<(Vec2, Vec2)> {
    let a = io.point(m!("Specify first extension line origin"))?;
    let b = io.point_from(m!("Specify second extension line origin"), a)?;
    if a.near(b, 0.0) {
        return Err(Stop::Fail(m!("The size must not be zero")));
    }
    Ok((a, b))
}

pub fn dim_linear(io: &mut Io) -> Res {
    let (a, b) = feet(io)?;
    linear(io, a, b)
}

fn linear(io: &mut Io, a: Vec2, b: Vec2) -> Res {
    let style = io.doc.settings().dim_style();
    let (mut text, mut angle) = (None, None);
    loop {
        let ask = io.ask(Want::Point, m!("Specify dimension line location")).key("T", "Text").key("H", "Horizontal").key("V", "Vertical").key("R", "Rotated");
        match ask.rubber(Rubber::None).get()? {
            Input::Point(at) => {
                let angle = angle.unwrap_or_else(|| side(BBox::new(a, b), at));
                let d = Dimension { text, ..Dimension::new(DimKind::Linear { a, b, at, angle }, style) };
                if d.measurement() < 1e-12 {
                    return Err(Stop::Fail(m!("The size must not be zero")));
                }
                io.env.last_dim = Some(add_dim(io, d));
                return Ok(());
            }
            Input::Key("T") => text = own_text(io)?,
            Input::Key("H") => angle = Some(0.0),
            Input::Key("V") => angle = Some(std::f64::consts::FRAC_PI_2),
            _ => angle = Some(io.angle(m!("Specify rotation angle"), 0.0, None)?),
        }
    }
}

/// Place of a dimension, and a text of its own if wanted.
fn place(io: &mut Io, msg: fn() -> crate::i18n::Msg) -> Res<(Vec2, Option<String>)> {
    let mut text = None;
    loop {
        match io.ask(Want::Point, msg()).key("T", "Text").rubber(Rubber::None).get()? {
            Input::Point(at) => return Ok((at, text)),
            _ => text = own_text(io)?,
        }
    }
}

pub fn own_text(io: &mut Io) -> Res<Option<String>> {
    Ok(Some(io.text(m!("Dimension text (<> is the measured value)"), "<>")?).filter(|s| s != "<>"))
}

pub fn dim_aligned(io: &mut Io) -> Res {
    let (a, b) = feet(io)?;
    let (at, text) = place(io, || m!("Specify dimension line location"))?;
    let style = io.doc.settings().dim_style();
    io.env.last_dim = Some(add_dim(io, Dimension { text, ..Dimension::aligned(a, b, at, style) }));
    Ok(())
}

/// What fits the object: a length for lines, a radius for arcs, a diameter for
/// circles, an angle for two lines. Two points give a length.
pub fn dim(io: &mut Io) -> Res {
    let round = |e: &Entity| matches!(e.kind, Kind::Line { .. } | Kind::Arc { .. } | Kind::Circle { .. } | Kind::Polyline(_));
    loop {
        let ask = io.ask(Want::Point, m!("Select an object or specify first extension line origin")).key("A", "Angular").key("C", "Continue");
        match ask.or_object(round).enter().undo().get()? {
            Input::Point(a) => {
                let b = io.point_from(m!("Specify second extension line origin"), a)?;
                if a.near(b, 0.0) {
                    return Err(Stop::Fail(m!("The size must not be zero")));
                }
                linear(io, a, b)?;
            }
            Input::Pick(i, p) => match near_curve(io, i, p) {
                Some(Curve::Line { a, b }) => dim_line(io, a, b)?,
                Some(Curve::Arc { c, r, sweep, .. }) => round_dim(io, c, r, sweep.abs() >= std::f64::consts::TAU - 1e-9)?,
                _ => return Err(Stop::Fail(m!("Select lines, arcs or circles"))),
            },
            Input::Key("A") => dim_angular(io)?,
            Input::Key(_) => return dim_continue(io),
            _ => return Ok(()),
        }
        io.keep();
    }
}

/// The part of an object that was pointed at.
pub fn near_curve(io: &Io, i: Id, p: Vec2) -> Option<Curve> {
    io.doc.get(i)?.kind.curves().into_iter().min_by(|a, b| a.project(p).1.dist(p).total_cmp(&b.project(p).1.dist(p)))
}

fn dim_line(io: &mut Io, a: Vec2, b: Vec2) -> Res {
    let straight = |e: &Entity| matches!(e.kind, Kind::Line { .. } | Kind::Polyline(_));
    let mut text = None;
    let at = loop {
        let ask = io.ask(Want::Point, m!("Specify dimension line location, or select a second line for the angle")).key("T", "Text");
        match ask.or_object(straight).rubber(Rubber::None).get()? {
            Input::Point(p) => break p,
            Input::Pick(i, p) => match near_curve(io, i, p) {
                Some(Curve::Line { a: c, b: d }) if (b - a).unit().cross((d - c).unit()).abs() > 1e-6 => {
                    let at = io.ask(Want::Point, m!("Specify dimension line location")).rubber(Rubber::None).point()?;
                    let kind = DimKind::between_lines((a, b), (c, d), at).ok_or(Stop::Fail(m!("The objects do not meet")))?;
                    let style = io.doc.settings().dim_style();
                    add_dim(io, Dimension { text, ..Dimension::new(kind, style) });
                    return Ok(());
                }
                _ => break p,
            },
            _ => text = own_text(io)?,
        }
    };
    // Along the line when the place is beside it, otherwise its width or height.
    let t = (at - a).dot(b - a) / (b - a).len2();
    let x = BBox::new(a, b);
    let style = io.doc.settings().dim_style();
    let d = if (0.0..=1.0).contains(&t) || a.x == b.x || a.y == b.y {
        Dimension::aligned(a, b, at, style)
    } else {
        Dimension::new(DimKind::Linear { a, b, at, angle: side(x, at) }, style)
    };
    io.env.last_dim = Some(add_dim(io, Dimension { text, ..d }));
    Ok(())
}

/// Horizontal or vertical, by the side the line is pulled to.
pub fn side(x: BBox, at: Vec2) -> f64 {
    let out = |v: f64, lo: f64, hi: f64| (lo - v).max(v - hi).max(0.0);
    if out(at.y, x.min.y, x.max.y) >= out(at.x, x.min.x, x.max.x) { 0.0 } else { std::f64::consts::FRAC_PI_2 }
}

fn round_dim(io: &mut Io, c: Vec2, r: f64, mut full: bool) -> Res {
    let mut text = None;
    let at = loop {
        match io.ask(Want::Point, m!("Specify start point of text")).key("R", "Radius").key("D", "Diameter").key("T", "Text").rubber(Rubber::None).get()? {
            Input::Point(p) => break p,
            Input::Key("T") => text = own_text(io)?,
            k => full = k == Input::Key("D"),
        }
    };
    let on = c + (at - c).unit() * r;
    let style = io.doc.settings().dim_style();
    let kind = if full { DimKind::Diameter { c, on, at } } else { DimKind::Radius { c, on, at } };
    add_dim(io, Dimension { text, ..Dimension::new(kind, style) });
    Ok(())
}

pub fn dim_continue(io: &mut Io) -> Res {
    let last = io.env.last_dim.and_then(|i| io.doc.get(i).cloned());
    let last = match last {
        Some(e) => e,
        None => {
            let linear = |e: &Entity| matches!(&e.kind, Kind::Dimension(d) if matches!(d.kind, DimKind::Linear { .. }));
            let (i, _) = io.ask(Want::Pick, m!("Select linear dimension")).filter(linear).locked().still().pick()?;
            io.doc.get(i).cloned().ok_or(Stop::Fail(m!("Nothing selected")))?
        }
    };
    let Kind::Dimension(d) = &last.kind else { return Err(Stop::Fail(m!("Nothing selected"))) };
    let DimKind::Linear { b, at, angle, .. } = d.kind else { return Err(Stop::Fail(m!("Select linear dimension"))) };
    let style = d.style.clone();
    let mut from = b;
    loop {
        match io.ask(Want::Point, m!("Specify next extension line origin")).base(from).rubber(Rubber::None).enter().undo().get()? {
            Input::Point(p) => {
                // Go on in the direction of the first dimension.
                let u = Vec2::polar(angle, 1.0);
                if (p - from).dot(u).abs() < 1e-12 {
                    continue;
                }
                let id = add_dim(io, Dimension::new(DimKind::Linear { a: from, b: p, at, angle }, style.clone()));
                io.env.last_dim = Some(id);
                from = p;
                io.keep();
            }
            _ => return Ok(()),
        }
    }
}

pub fn pick_circle(io: &mut Io) -> Res<(Vec2, f64, Vec2)> {
    let round = |e: &Entity| matches!(&e.kind, Kind::Circle { .. } | Kind::Arc { .. } | Kind::Polyline(_));
    let (i, p) = io.ask(Want::Pick, m!("Select arc or circle")).filter(round).locked().still().pick()?;
    let near = io.doc.get(i).into_iter().flat_map(|e| e.kind.curves()).min_by(|a, b| a.project(p).1.dist(p).total_cmp(&b.project(p).1.dist(p)));
    match near {
        Some(Curve::Arc { c, r, .. }) => Ok((c, r, p)),
        _ => Err(Stop::Fail(m!("Select arc or circle"))),
    }
}

pub fn dim_radius(io: &mut Io) -> Res {
    let (c, r, _) = pick_circle(io)?;
    let (at, text) = place(io, || m!("Specify start point of text"))?;
    let style = io.doc.settings().dim_style();
    add_dim(io, Dimension { text, ..Dimension::new(DimKind::Radius { c, on: c + (at - c).unit() * r, at }, style) });
    Ok(())
}

pub fn dim_diameter(io: &mut Io) -> Res {
    let (c, r, _) = pick_circle(io)?;
    let (at, text) = place(io, || m!("Specify start point of text"))?;
    let style = io.doc.settings().dim_style();
    add_dim(io, Dimension { text, ..Dimension::new(DimKind::Diameter { c, on: c + (at - c).unit() * r, at }, style) });
    Ok(())
}

pub fn dim_angular(io: &mut Io) -> Res {
    let straight = |e: &Entity| matches!(e.kind, Kind::Line { .. } | Kind::Polyline(_));
    let mut side = |msg| -> Res<(Vec2, Vec2)> {
        let (i, p) = io.ask(Want::Pick, msg).filter(straight).locked().still().pick()?;
        let c = io.doc.get(i).into_iter().flat_map(|e| e.kind.curves()).min_by(|a, b| a.project(p).1.dist(p).total_cmp(&b.project(p).1.dist(p)));
        match c {
            Some(Curve::Line { a, b }) => Ok((a, b)),
            _ => Err(Stop::Fail(m!("Select a straight segment"))),
        }
    };
    let l = side(m!("Select first line"))?;
    let k = side(m!("Select second line"))?;
    let at = io.ask(Want::Point, m!("Specify dimension line location")).rubber(Rubber::None).point()?;
    let style = io.doc.settings().dim_style();
    let kind = DimKind::between_lines(l, k, at).ok_or(Stop::Fail(m!("The objects do not meet")))?;
    add_dim(io, Dimension::new(kind, style));
    Ok(())
}

pub fn leader(io: &mut Io) -> Res {
    let mut p = vec![io.point(m!("Specify leader arrowhead location"))?];
    loop {
        match io.ask(Want::Point, m!("Specify next point")).base(p[p.len() - 1]).enter().undo().get()? {
            Input::Point(q) if q.near(p[p.len() - 1], 0.0) => {}
            Input::Point(q) => p.push(q),
            _ => break,
        }
    }
    if p.len() < 2 {
        return Ok(());
    }
    let st = io.doc.settings().dim_style();
    let (u, s) = ((p[1] - p[0]).unit(), st.arrow_size * st.scale);
    let w = u.perp() * (s / 6.0);
    let head = vec![p[0].into(), (p[0] + u * s + w).into(), (p[0] + u * s - w).into()];
    io.doc.add(Kind::Polyline(Polyline::new(p.iter().copied(), false)));
    io.doc.add(Kind::Hatch(Hatch { loops: vec![head], fill: HatchFill::Solid }));
    let s = io.text(m!("Enter text"), "")?;
    if !s.trim().is_empty() {
        let end = p[p.len() - 1];
        let right = end.x >= p[p.len() - 2].x;
        let gap = st.text_gap * st.scale;
        io.doc.add(Kind::Text(Text {
            halign: if right { HAlign::Left } else { HAlign::Right },
            valign: VAlign::Middle,
            ..Text::new(end + vec2(if right { gap } else { -gap }, 0.0), st.text_height * st.scale, s.replace("\\P", "\n"))
        }));
    }
    Ok(())
}

pub fn frame(io: &mut Io) -> Res {
    let s = io.doc.settings().clone();
    let title = io.text(m!("Drawing title"), "")?;
    let number = io.text(m!("Drawing number"), "")?;
    let author = io.text(m!("Drawn by"), "")?;
    let k = s.scale;
    let sheet = vec2(s.paper.0, s.paper.1) * k;
    // Jw_cad drawings have the sheet centred on the origin.
    let min = if s.groups.is_empty() { Vec2::ZERO } else { sheet * -0.5 };
    let b = BBox { min: min + vec2(10.0, 10.0) * k, max: min + sheet - vec2(10.0, 10.0) * k };
    let scale = super::layout::scale_of_sheet(io.doc);
    let layer = io.doc.tables_mut().add_layer(Layer::new("FRAME"));
    let mut add = |kind: Kind, weight: Option<u16>| {
        io.doc.insert(Entity { props: Props { layer, weight, ..Props::default() }, kind });
    };
    add(Kind::Polyline(Polyline::new(b.corners(), true)), Some(50));
    // Title block: 120 × 24 mm in the lower right corner.
    let o = vec2(b.max.x - 120.0 * k, b.min.y);
    let at = |x: f64, y: f64| o + vec2(x, y) * k;
    add(Kind::Polyline(Polyline::new([at(0., 0.), at(0., 24.), at(120., 24.)], false)), Some(50));
    for (p, q) in [(at(0., 12.), at(120., 12.)), (at(40., 0.), at(40., 12.)), (at(80., 0.), at(80., 24.))] {
        add(Kind::Line { a: p, b: q }, None);
    }
    let cells = [
        (0.0, 12.0, 80.0, m!("Title"), title, 4.0),
        (80.0, 12.0, 40.0, m!("Number"), number, 3.0),
        (0.0, 0.0, 40.0, m!("Drawn by"), author, 3.0),
        (40.0, 0.0, 40.0, m!("Scale"), scale, 3.0),
        (80.0, 0.0, 40.0, m!("Sheet"), format!("{} x {}", input::fmt(s.paper.0), input::fmt(s.paper.1)), 3.0),
    ];
    for (x, y, w, label, value, h) in cells {
        add(Kind::Text(Text { valign: VAlign::Top, ..Text::new(at(x + 1.0, y + 11.0), 1.8 * k, label.to_string()) }), None);
        if !value.is_empty() {
            let mut t = Text { halign: HAlign::Center, valign: VAlign::Middle, ..Text::new(at(x + w / 2.0, y + 4.5), h * k, value) };
            let long = t.line_width(&t.content);
            t.width = ((w - 3.0) * k / long).min(1.0);
            add(Kind::Text(t), None);
        }
    }
    Ok(())
}
