//! The drawing: entities, tables and the undo journal.
use crate::curve::Curve;
use crate::dimension::DimStyle;
use crate::entity::*;
use crate::geom::*;
use crate::index::Index;
use crate::layout::{Layout, MODEL, Placed, Space, Viewport};
use crate::picture::Pictures;
use crate::style::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

pub type Id = u64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LayerId(pub u32);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    pub color: Color,
    pub linetype: Arc<str>,
    /// 1/100 mm; `None` = default.
    #[serde(default)]
    pub weight: Option<u16>,
    pub visible: bool,
    /// Put away on purpose: unlike one that is off, it cannot be current and `ALL` passes it by.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub frozen: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default = "yes")]
    pub plot: bool,
}

fn yes() -> bool {
    true
}

impl Layer {
    pub fn new(name: impl Into<String>) -> Layer {
        Layer {
            name: name.into(),
            color: Color::Aci(7),
            linetype: CONTINUOUS.into(),
            weight: None,
            visible: true,
            frozen: false,
            locked: false,
            plot: true,
        }
    }
    pub fn is_shown(&self) -> bool {
        self.visible && !self.frozen
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub base: Vec2,
    pub entities: Vec<Entity>,
    /// Variable texts; each insert carries its own values.
    #[serde(default)]
    pub attdefs: Vec<AttDef>,
    /// Where wires and pipes connect (schematic symbols only).
    #[serde(default)]
    pub pins: Vec<Vec2>,
    /// Kind of group in SXF data (1–4), carried by Jw_cad in the block name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sxf: Option<char>,
    /// The drawing this comes from, if it is to follow that one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttDef {
    pub tag: String,
    /// Placement; `content` is the default value.
    pub text: Text,
}

/// Jw_cad layer group (0–F).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayerGroup {
    pub name: String,
    pub scale: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Denominator of the drawing scale: 100 for 1/100.
    pub scale: f64,
    /// Global linetype multiplier on top of `scale`.
    pub ltscale: f64,
    /// Sheet size in mm.
    pub paper: (f64, f64),
    /// On paper. TEXTSIZE shows and takes it times `scale`, and LTSCALE does the same.
    pub text_height: f64,
    pub dim: DimStyle,
    /// Jw_cad layer groups; empty unless the drawing came from a JWW file.
    #[serde(default)]
    pub groups: Vec<LayerGroup>,
    /// Line weight in mm for each colour, for what has no weight of its own.
    #[serde(default)]
    pub pens: BTreeMap<u8, f64>,
    /// Only of a drawing that came from a JWW file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jw: Option<Arc<JwLook>>,
    /// Number in `style::UNITS` of the unit a DXF is written in. 0 and all others are millimetres, as is everything in here.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub unit: u8,
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

/// How Jw_cad draws the lines and points of a file. Shaku has its own way and only gives this back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JwLook {
    /// Line types 2–9: bits, dots, pitch, pitch on paper.
    pub lines: [[u32; 4]; 8],
    /// The five that look drawn by hand: bits, swing and pitch, swing and pitch on paper.
    pub rough: [[u32; 5]; 5],
    /// The double length ones, 16–19, like `lines`.
    pub long: [[u32; 4]; 4],
    /// 1 where points are discs of the radii below: on the screen, on paper.
    pub discs: [u32; 2],
    /// For each pen, in mm.
    pub radii: [f64; 10],
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            scale: 1.0,
            ltscale: 1.0,
            paper: (420.0, 297.0),
            text_height: 3.0,
            dim: DimStyle::default(),
            groups: vec![],
            pens: BTreeMap::new(),
            jw: None,
            unit: 0,
        }
    }
}

impl Settings {
    /// The sheet at real size: from the origin, or around it in drawings that come from Jw_cad.
    pub fn sheet(&self) -> BBox {
        let size = vec2(self.paper.0, self.paper.1) * self.scale;
        let min = if self.groups.is_empty() { Vec2::ZERO } else { size * -0.5 };
        BBox { min, max: min + size }
    }
    /// Dimension style with the drawing scale applied.
    pub fn dim_style(&self) -> DimStyle {
        DimStyle { scale: self.scale, ..self.dim.clone() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tables {
    pub layers: BTreeMap<LayerId, Layer>,
    pub current_layer: LayerId,
    pub linetypes: Vec<Linetype>,
    pub blocks: BTreeMap<Arc<str>, Arc<Block>>,
    pub settings: Settings,
    /// Properties given to new entities (layer is `current_layer`).
    #[serde(default)]
    pub current: CurrentProps,
    /// Files of the images in the drawing.
    #[serde(default, skip_serializing_if = "Pictures::is_empty")]
    pub pictures: Pictures,
    /// Places in the drawing order of the objects that are not where their number puts them.
    /// Files keep the order itself.
    #[serde(skip)]
    pub order: BTreeMap<Id, i64>,
    /// Hidden for now, one by one. Not saved, so that nobody misses them later.
    #[serde(skip)]
    pub hidden: BTreeSet<Id>,
    /// In the order of their tabs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layouts: Vec<Layout>,
    /// Layer settings kept under a name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layer_states: BTreeMap<String, BTreeMap<LayerId, Layer>>,
    /// Parts of the drawing to go back to.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub views: BTreeMap<String, BBox>,
    /// Where one is. Scale, sheet and layer groups in the settings are those of this place.
    #[serde(skip)]
    space: Space,
    /// Those of the model, as long as one is on a layout.
    #[serde(skip)]
    away: Option<(f64, (f64, f64), Vec<LayerGroup>)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CurrentProps {
    pub color: Color,
    pub linetype: LinetypeRef,
    pub weight: Option<u16>,
}

impl Default for Tables {
    fn default() -> Self {
        Tables {
            layers: BTreeMap::from([(LayerId(0), Layer::new("0"))]),
            current_layer: LayerId(0),
            linetypes: default_linetypes(),
            blocks: BTreeMap::new(),
            settings: Settings::default(),
            current: CurrentProps::default(),
            pictures: Pictures::default(),
            order: BTreeMap::new(),
            hidden: BTreeSet::new(),
            layouts: vec![],
            layer_states: BTreeMap::new(),
            views: BTreeMap::new(),
            space: MODEL,
            away: None,
        }
    }
}

impl Tables {
    pub fn layer(&self, id: LayerId) -> &Layer {
        // Every entity's layer exists; fall back to the first one for safety.
        self.layers.get(&id).unwrap_or_else(|| self.layers.values().next().expect("at least one layer"))
    }
    pub fn layer_by_name(&self, name: &str) -> Option<LayerId> {
        self.layers.iter().find(|(_, l)| l.name.eq_ignore_ascii_case(name)).map(|(i, _)| *i)
    }
    pub fn add_layer(&mut self, layer: Layer) -> LayerId {
        if let Some(id) = self.layer_by_name(&layer.name) {
            return id;
        }
        let id = LayerId(self.layers.keys().last().map_or(0, |l| l.0 + 1));
        self.layers.insert(id, layer);
        id
    }
    pub fn layout(&self, id: Space) -> Option<&Layout> {
        self.layouts.iter().find(|l| l.id == id)
    }
    pub fn layout_by_name(&self, name: &str) -> Option<&Layout> {
        self.layouts.iter().find(|l| l.name.to_lowercase() == name.to_lowercase())
    }
    /// Go to the model or to a layout that exists. One that is gone already may be left too.
    fn turn(&mut self, to: Space) {
        let next = self.layout(to).map(|l| l.paper);
        if self.space == to || (to != MODEL && next.is_none()) {
            return;
        }
        let s = &mut self.settings;
        if self.space == MODEL {
            self.away = Some((s.scale, s.paper, std::mem::take(&mut s.groups)));
        } else if let Some(l) = self.layouts.iter_mut().find(|l| l.id == self.space) {
            l.paper = s.paper;
        }
        match next {
            Some(paper) => (s.scale, s.paper) = (1.0, paper),
            None => {
                if let Some(m) = self.away.take() {
                    (s.scale, s.paper, s.groups) = m;
                }
            }
        }
        self.space = to;
    }
    /// Equal but for the place one is at.
    fn same(&self, o: &Tables) -> bool {
        if self.space == o.space {
            return self == o;
        }
        let mut t = self.clone();
        t.turn(o.space);
        t == *o
    }
    pub fn linetype(&self, name: &str) -> Option<&Linetype> {
        self.linetypes.iter().find(|l| l.name.eq_ignore_ascii_case(name))
    }
}

/// Where to put objects in the drawing order.
#[derive(Clone, Debug, PartialEq)]
pub enum Stack {
    Front,
    Back,
    Above(Vec<Id>),
    Under(Vec<Id>),
}

struct Change {
    space: Space,
    id: Id,
    before: Option<Arc<Entity>>,
    after: Option<Arc<Entity>>,
}

/// An object in two states; `None` is where there is none.
#[derive(Clone, Debug, PartialEq)]
pub struct Swap {
    pub space: Space,
    pub id: Id,
    pub was: Option<Arc<Entity>>,
    pub is: Option<Arc<Entity>>,
}

impl Swap {
    /// What is expected there, and what shall take its place.
    fn sides(&self, back: bool) -> [&Option<Arc<Entity>>; 2] {
        if back { [&self.is, &self.was] } else { [&self.was, &self.is] }
    }
}

struct Step {
    label: String,
    changes: Vec<Change>,
    tables: Option<(Arc<Tables>, Arc<Tables>)>,
    /// Where it was done.
    space: Space,
    /// Number for the next entity before the step.
    next: Id,
}

/// A finished step taken off again; see `Document::take_back`.
pub struct Taken {
    step: Step,
    revision: u64,
    next: Id,
}

/// A step being recorded, and what is needed to take it back without a trace.
struct Open {
    label: String,
    tables: Arc<Tables>,
    changes: Vec<Change>,
    revision: u64,
    next: Id,
}

/// An open step lifted off the drawing, to be put back with `resume`.
pub struct Pending {
    open: Open,
    tables: Arc<Tables>,
    revision: u64,
    next: Id,
}

/// State before a group of steps; see `Document::group`.
pub struct Group {
    label: String,
    spaces: Spaces,
    tables: Arc<Tables>,
    next: Id,
    revision: u64,
    journal: Journal,
}

#[derive(Default)]
struct Journal {
    open: Option<Open>,
    undo: Vec<Step>,
    redo: Vec<Step>,
}

const MAX_UNDO: usize = 1000;

/// Where everything is, made at the first question, and what may have changed since the last one.
#[derive(Default)]
struct Places {
    index: Option<Index>,
    changed: Vec<Id>,
}

type Objects = BTreeMap<Id, Arc<Entity>>;
/// Shared with snapshots, which makes those cheap; the next change copies the map, not the objects.
type Spaces = BTreeMap<Space, Arc<Objects>>;
static NOTHING: Objects = BTreeMap::new();

/// Everything but `everywhere`, `lookup` and undo deals with the place one is at, the model or a
/// layout. Commands therefore work the same in both, and know nothing about layouts.
#[derive(Default)]
pub struct Document {
    spaces: Spaces,
    tables: Arc<Tables>,
    next: Id,
    /// Equal revisions mean equal contents; a rollback brings the old one back.
    revision: u64,
    last_revision: u64,
    journal: Journal,
    places: Mutex<BTreeMap<Space, Places>>,
}

impl Document {
    pub fn new() -> Document {
        Document { next: 1, ..Default::default() }
    }

    /// The contents as they are now, without the steps to undo. Cheap: objects are shared.
    pub fn snapshot(&self) -> Document {
        let (spaces, tables) = (self.spaces.clone(), self.tables.clone());
        Document { spaces, tables, next: self.next, revision: self.revision, last_revision: self.last_revision, ..Document::default() }
    }

    /// What is needed to draw its objects, without them. In a layout that includes the model.
    pub fn shell(&self) -> Document {
        let model = self.spaces.get(&MODEL).filter(|_| self.space() != MODEL);
        Document { spaces: model.map(|m| (MODEL, m.clone())).into_iter().collect(), tables: self.tables.clone(), ..Document::default() }
    }
    /// Whether an object that both have looks the same in both.
    pub fn looks_like(&self, o: &Document) -> bool {
        let (a, b) = (&self.tables, &o.tables);
        let model = |d: &Document| d.spaces.get(&MODEL).map(Arc::as_ptr);
        a.space == b.space
            && (Arc::ptr_eq(a, b) || a.settings == b.settings && a.layers == b.layers && a.hidden == b.hidden && a.linetypes == b.linetypes && a.blocks == b.blocks && a.pictures == b.pictures)
            && (a.space == MODEL || model(self) == model(o))
    }

    pub fn tables(&self) -> &Tables {
        &self.tables
    }
    pub fn settings(&self) -> &Settings {
        &self.tables.settings
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    fn objects(&self, space: Space) -> &Objects {
        self.spaces.get(&space).map_or(&NOTHING, |o| o)
    }
    fn here(&self) -> &Objects {
        self.objects(self.space())
    }
    pub fn len(&self) -> usize {
        self.here().len()
    }
    pub fn is_empty(&self) -> bool {
        self.here().is_empty()
    }
    pub fn get(&self, id: Id) -> Option<&Arc<Entity>> {
        self.here().get(&id)
    }
    /// In drawing order.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (Id, &Arc<Entity>)> {
        self.iter_in(self.space())
    }
    pub fn iter_in(&self, space: Space) -> impl DoubleEndedIterator<Item = (Id, &Arc<Entity>)> {
        let all = self.objects(space).iter().map(|(i, e)| (*i, e));
        let order = &self.tables.order;
        let (plain, sorted) = if order.is_empty() { (Some(all), vec![]) } else { (None, self.sorted(all)) };
        plain.into_iter().flatten().chain(sorted)
    }
    /// Whether objects lie on one another in the order of their numbers.
    pub fn is_plain(&self) -> bool {
        self.tables.order.is_empty()
    }
    /// Those with these numbers, in the order of the numbers.
    pub fn numbered(&self, ids: std::ops::Range<Id>) -> impl Iterator<Item = (Id, &Arc<Entity>)> {
        self.here().range(ids).map(|(i, e)| (*i, e))
    }
    fn sorted<'a>(&self, all: impl Iterator<Item = (Id, &'a Arc<Entity>)>) -> Vec<(Id, &'a Arc<Entity>)> {
        let mut v: Vec<(i64, (Id, &Arc<Entity>))> = all.map(|x| (self.place(x.0), x)).collect();
        // Mostly in order already, which this sort makes use of.
        v.sort_by_key(|x| x.0);
        v.into_iter().map(|x| x.1).collect()
    }
    /// In the order they were made in.
    pub fn ids(&self) -> impl DoubleEndedIterator<Item = Id> {
        self.here().keys().copied()
    }
    /// Place in the drawing order: later ones cover earlier ones.
    pub fn place(&self, id: Id) -> i64 {
        self.tables.order.get(&id).copied().unwrap_or(id as i64)
    }
    pub fn last_id(&self) -> Option<Id> {
        self.here().keys().last().copied()
    }

    /// No object has a higher number, wherever it is.
    pub fn newest(&self) -> Id {
        self.next.saturating_sub(1)
    }

    /// The same objects and settings, whichever are hidden.
    pub fn same_objects(&self, o: &Document) -> bool {
        let mut both = self.everywhere().zip(o.everywhere());
        let same = self.everywhere().count() == o.everywhere().count() && both.all(|(a, b)| (a.0, a.1) == (b.0, b.1) && Arc::ptr_eq(a.2, b.2));
        same && (self.tables.same(&o.tables) || Tables { hidden: o.tables.hidden.clone(), ..(*self.tables).clone() }.same(&o.tables))
    }

    // ---- model and layouts ------------------------------------------------

    pub fn space(&self) -> Space {
        self.tables.space
    }
    /// Go to the model or a layout. Not a change of the drawing: there is nothing to undo or to save.
    pub fn switch(&mut self, to: Space) {
        if to != self.space() {
            Arc::make_mut(&mut self.tables).turn(to);
        }
    }
    /// Every length of the model times `k`, as when its unit changes. Sheets stay, and so does what dimensions say.
    /// Of the blocks in `keep` the inserts change instead, since others of the same size may follow.
    pub fn resize(&mut self, k: f64, keep: impl Fn(&str) -> bool) {
        let at = self.space();
        let inserts = |e: &mut Entity, k: f64| {
            if let Kind::Insert(i) = &mut e.kind {
                (i.sx, i.sy) = (i.sx * k, i.sy * k);
            }
        };
        let kept = |e: &Entity| matches!(&e.kind, Kind::Insert(i) if keep(&i.block));
        for space in self.all_spaces() {
            self.switch(space);
            let all: Vec<(Id, Entity)> = self.iter().map(|(i, e)| (i, e.as_ref().clone())).collect();
            for (id, mut e) in all {
                let stays = kept(&e);
                match &mut e.kind {
                    _ if space == MODEL => {
                        in_unit(&mut e, k);
                        if stays {
                            inserts(&mut e, k);
                        }
                    }
                    // Only what a sheet shows is in the unit of the model.
                    Kind::Viewport(v) => (v.target, v.scale) = (v.target * k, v.scale * k),
                    Kind::Insert(_) if !stays => inserts(&mut e, 1.0 / k),
                    _ => continue,
                }
                self.replace(id, e);
            }
        }
        self.switch(MODEL);
        let t = self.tables_mut();
        for (_, b) in t.blocks.iter_mut().filter(|(n, _)| !keep(n)) {
            let b = Arc::make_mut(b);
            b.base = b.base * k;
            b.pins.iter_mut().for_each(|p| *p = *p * k);
            for e in &mut b.entities {
                in_unit(e, k);
                if kept(e) {
                    inserts(e, k);
                }
            }
            b.attdefs.iter_mut().for_each(|a| a.text = a.text.transform(&Transform::scale(k, k)));
        }
        t.views.values_mut().for_each(|v| *v = BBox { min: v.min * k, max: v.max * k });
        t.settings.groups.iter_mut().for_each(|g| g.scale *= k);
        t.settings.scale *= k;
        t.settings.dim.factor /= k;
        self.switch(at);
    }
    /// The same drawing seen from another place.
    pub fn view(&self, space: Space) -> Document {
        let mut d = self.snapshot();
        d.switch(space);
        d
    }
    /// The model, then the layouts in their order.
    pub fn all_spaces(&self) -> Vec<Space> {
        std::iter::once(MODEL).chain(self.tables.layouts.iter().map(|l| l.id)).collect()
    }
    pub fn everywhere(&self) -> impl Iterator<Item = Placed<'_>> {
        self.all_spaces().into_iter().flat_map(|s| self.iter_in(s).map(move |(i, e)| (s, i, e)))
    }
    /// Objects in the model and on all layouts.
    pub fn total(&self) -> usize {
        self.spaces.values().map(|o| o.len()).sum()
    }
    /// Every id, in the order in which files keep the objects.
    pub fn all_ids(&self) -> Vec<Id> {
        self.spaces.keys().flat_map(|s| self.iter_in(*s).map(|x| x.0)).collect()
    }
    pub fn lookup(&self, id: Id) -> Option<(Space, &Arc<Entity>)> {
        self.spaces.iter().find_map(|(s, o)| Some((*s, o.get(&id)?)))
    }
    /// Sheet of the model or a layout, wherever one is.
    pub fn paper_of(&self, space: Space) -> (f64, f64) {
        let t = &self.tables;
        match t.layout(space) {
            _ if space == t.space => t.settings.paper,
            Some(l) => l.paper,
            None => t.away.as_ref().map_or(t.settings.paper, |a| a.1),
        }
    }
    pub fn count_in(&self, space: Space) -> usize {
        self.objects(space).len()
    }

    pub fn add_layout(&mut self, name: &str, paper: (f64, f64)) -> Space {
        // Not one that undo could bring back.
        let used = self.spaces.keys().copied().chain(self.tables.layouts.iter().map(|l| l.id));
        let id = used.max().unwrap_or(MODEL) + 1;
        self.spaces.insert(id, Arc::default());
        self.tables_mut().layouts.push(Layout { id, name: name.into(), paper });
        id
    }
    pub fn copy_layout(&mut self, from: Space, name: &str) -> Option<Space> {
        let at = self.tables.layouts.iter().position(|l| l.id == from)?;
        let paper = self.paper_of(from);
        let to = self.add_layout(name, paper);
        let t = self.tables_mut();
        let new = t.layouts.pop()?;
        t.layouts.insert(at + 1, new);
        let all: Vec<Arc<Entity>> = self.iter_in(from).map(|x| x.1.clone()).collect();
        for e in all {
            let id = self.next.max(1);
            self.next = id + 1;
            self.set(to, id, Some(e));
        }
        Some(to)
    }
    pub fn remove_layout(&mut self, id: Space) {
        let all: Vec<Id> = self.objects(id).keys().copied().collect();
        all.into_iter().for_each(|i| self.set(id, i, None));
        let t = self.tables_mut();
        t.layouts.retain(|l| l.id != id);
        if t.space == id {
            t.turn(MODEL);
        }
    }

    // ---- mutation -------------------------------------------------------

    fn touch(&mut self) {
        self.last_revision += 1;
        self.revision = self.last_revision;
    }

    pub fn tables_mut(&mut self) -> &mut Tables {
        self.touch();
        Arc::make_mut(&mut self.tables)
    }

    /// Every change of an object goes through here.
    fn put(&mut self, space: Space, id: Id, e: &Option<Arc<Entity>>) -> Option<Arc<Entity>> {
        let p = self.places.get_mut().unwrap_or_else(PoisonError::into_inner);
        if let Some(p) = p.get_mut(&space).filter(|p| p.index.is_some()) {
            p.changed.push(id);
        }
        let all = Arc::make_mut(self.spaces.entry(space).or_default());
        match e {
            Some(e) => all.insert(id, e.clone()),
            None => all.remove(&id),
        }
    }

    fn set(&mut self, space: Space, id: Id, after: Option<Arc<Entity>>) {
        self.touch();
        let before = self.put(space, id, &after);
        if let Some(o) = &mut self.journal.open {
            o.changes.push(Change { space, id, before, after });
        }
    }

    pub fn insert(&mut self, e: Entity) -> Id {
        let id = self.next.max(1);
        self.next = id + 1;
        self.set(self.space(), id, Some(Arc::new(e)));
        id
    }

    /// A number no group has yet.
    pub fn new_group(&self) -> u32 {
        self.everywhere().filter_map(|x| x.2.props.group).max().unwrap_or(0) + 1
    }

    /// Add with the current layer and properties.
    pub fn add(&mut self, kind: Kind) -> Id {
        let props = self.current_props();
        self.insert(Entity { props, kind })
    }

    pub fn current_props(&self) -> Props {
        let c = &self.tables.current;
        Props {
            layer: self.tables.current_layer,
            color: c.color,
            linetype: c.linetype.clone(),
            ltscale: 1.0,
            weight: c.weight,
            group: None,
        }
    }

    pub fn replace(&mut self, id: Id, e: Entity) {
        if self.here().contains_key(&id) {
            self.set(self.space(), id, Some(Arc::new(e)));
        }
    }

    pub fn set_kind(&mut self, id: Id, kind: Kind) {
        if let Some(e) = self.get(id) {
            let props = e.props.clone();
            self.replace(id, Entity { props, kind });
        }
    }

    pub fn remove(&mut self, id: Id) {
        if self.here().contains_key(&id) {
            self.set(self.space(), id, None);
        }
    }

    /// Whether these can be turned into what they are, or back into what they were: nobody has changed them
    /// since, and what the others need is still there.
    pub fn can_swap(&self, v: &[Swap], back: bool) -> bool {
        let t = &self.tables;
        v.iter().all(|s| {
            let [from, to] = s.sides(back);
            let same = match (self.objects(s.space).get(&s.id), from) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
                (a, b) => a.is_none() && b.is_none(),
            };
            same && to.as_ref().is_none_or(|e| {
                let whole = match &e.kind {
                    Kind::Insert(i) => t.blocks.contains_key(&i.block),
                    Kind::Image(i) => t.pictures.get(&i.file).is_some(),
                    _ => true,
                };
                whole && t.layers.contains_key(&e.props.layer) && (s.space == MODEL || t.layout(s.space).is_some())
            })
        })
    }
    pub fn swap(&mut self, v: &[Swap], back: bool) {
        for s in v {
            self.next = self.next.max(s.id + 1);
            self.set(s.space, s.id, s.sides(back)[1].clone());
        }
    }

    /// Give a drawing just read the numbers its objects had, in the order of `all_ids`.
    pub fn renumber(&mut self, ids: &[Id]) -> bool {
        if ids.len() != self.total() || ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
            return false;
        }
        let (mut spaces, mut order, mut at) = (Spaces::new(), BTreeMap::new(), 0);
        for space in self.spaces.keys() {
            let all: Vec<_> = self.iter_in(*space).map(|x| x.1.clone()).collect();
            let new = &ids[at..at + all.len()];
            at += all.len();
            // The places are those of the numbers, given out anew.
            let mut places = new.to_vec();
            places.sort_unstable();
            order.extend(new.iter().zip(places).filter(|(i, p)| *i != p).map(|(i, p)| (*i, p as i64)));
            spaces.insert(*space, Arc::new(new.iter().copied().zip(all).collect()));
        }
        self.tables_mut().order = order;
        (self.spaces, self.next, self.places) = (spaces, ids.iter().max().map_or(1, |i| i + 1), Mutex::default());
        true
    }

    /// Move objects in the drawing order; among themselves they keep it. Returns whether that was possible.
    pub fn stack(&mut self, ids: &[Id], to: &Stack) -> bool {
        let mut ids: Vec<Id> = ids.iter().copied().filter(|i| self.here().contains_key(i)).collect();
        ids.sort_by_key(|i| self.place(*i));
        ids.dedup();
        let mut new: Vec<(Id, i64)> = vec![];
        match to {
            // Numbers of objects still to come are never used for these, which leaves new objects on top.
            Stack::Front => {
                let from = self.next.max(1);
                self.next = from + ids.len() as Id;
                new.extend(ids.iter().zip(from as i64..).map(|(i, n)| (*i, n)));
            }
            Stack::Back => {
                let least = self.tables.order.values().copied().min().unwrap_or(0).min(0);
                new.extend(ids.iter().zip(least - ids.len() as i64..).map(|(i, n)| (*i, n)));
            }
            Stack::Above(others) | Stack::Under(others) => {
                let moving: BTreeSet<Id> = ids.iter().copied().collect();
                let others = others.iter().filter(|i| !moving.contains(i) && self.here().contains_key(i));
                let above = matches!(to, Stack::Above(_));
                let Some(at) = (if above { others.max_by_key(|i| self.place(**i)) } else { others.min_by_key(|i| self.place(**i)) }).copied() else { return false };
                // The same places, given out again.
                let old: Vec<Id> = self.iter().map(|x| x.0).collect();
                let mut then: Vec<Id> = Vec::with_capacity(old.len());
                for i in old.iter().filter(|i| !moving.contains(i)) {
                    if *i != at {
                        then.push(*i);
                    } else if above {
                        then.push(at);
                        then.extend(&ids);
                    } else {
                        then.extend(&ids);
                        then.push(at);
                    }
                }
                new.extend(then.iter().zip(&old).filter(|(a, b)| a != b).map(|(a, b)| (*a, self.place(*b))));
            }
        }
        let order = &mut self.tables_mut().order;
        for (id, n) in new {
            if n == id as i64 { order.remove(&id) } else { order.insert(id, n) };
        }
        true
    }

    // ---- undo -----------------------------------------------------------

    /// Start recording one undo step. Nested calls are ignored.
    pub fn begin(&mut self, label: &str) {
        if self.journal.open.is_none() {
            self.journal.open = Some(Open {
                label: label.into(),
                tables: self.tables.clone(),
                changes: vec![],
                revision: self.revision,
                next: self.next,
            });
        }
    }

    /// Finish the step; returns whether anything changed.
    pub fn commit(&mut self) -> bool {
        let Some(Open { label, tables: before, changes, next, .. }) = self.journal.open.take() else { return false };
        let tables = (!before.same(&self.tables)).then(|| (before, self.tables.clone()));
        if changes.is_empty() && tables.is_none() {
            return false;
        }
        self.push(Step { label, changes, tables, next, space: self.space() });
        true
    }

    fn push(&mut self, s: Step) {
        self.journal.undo.push(s);
        if self.journal.undo.len() > MAX_UNDO {
            self.journal.undo.remove(0);
        }
        self.journal.redo.clear();
    }

    /// The last two steps are undone as one.
    pub fn join(&mut self) {
        let Some(b) = self.journal.undo.pop() else { return };
        let Some(a) = self.journal.undo.last_mut() else { return self.journal.undo.push(b) };
        a.changes.extend(b.changes);
        a.tables = match (a.tables.take(), b.tables) {
            (Some(x), Some(y)) => Some((x.0, y.1)),
            (x, y) => x.or(y),
        };
    }

    /// Take the open step off the drawing, leaving it as it was at `begin`.
    pub fn suspend(&mut self) -> Option<Pending> {
        let open = self.journal.open.take()?;
        for c in open.changes.iter().rev() {
            self.put(c.space, c.id, &c.before);
        }
        let tables = std::mem::replace(&mut self.tables, open.tables.clone());
        let revision = std::mem::replace(&mut self.revision, open.revision);
        let next = std::mem::replace(&mut self.next, open.next);
        Some(Pending { open, tables, revision, next })
    }

    /// Undo of `suspend`.
    pub fn resume(&mut self, p: Pending) {
        for c in &p.open.changes {
            self.put(c.space, c.id, &c.after);
        }
        (self.tables, self.revision, self.next) = (p.tables, p.revision, p.next);
        self.journal.open = Some(p.open);
    }

    /// Drop the open step.
    pub fn rollback(&mut self) {
        self.suspend();
    }

    pub fn is_open(&self) -> bool {
        self.journal.open.is_some()
    }

    /// Run several steps as one: a success becomes a single undo step, a
    /// failure leaves the drawing exactly as it was.
    pub fn group(&mut self, label: &str) -> Group {
        self.commit();
        Group {
            label: label.into(),
            spaces: self.spaces.clone(),
            tables: self.tables.clone(),
            next: self.next,
            revision: self.revision,
            journal: std::mem::take(&mut self.journal),
        }
    }

    pub fn end_group(&mut self, g: Group, keep: bool) {
        self.commit();
        self.journal = g.journal;
        if !keep {
            self.places = Mutex::default();
            (self.spaces, self.tables, self.next, self.revision) = (g.spaces, g.tables, g.next, g.revision);
            return;
        }
        let mut changes = vec![];
        let spaces: BTreeSet<Space> = self.spaces.keys().chain(g.spaces.keys()).copied().collect();
        for space in spaces {
            let (was, now) = (g.spaces.get(&space).map_or(&NOTHING, |o| o), self.objects(space));
            if std::ptr::eq(was, now) {
                continue;
            }
            for (id, e) in now {
                let old = was.get(id);
                if !old.is_some_and(|o| Arc::ptr_eq(o, e)) {
                    changes.push(Change { space, id: *id, before: old.cloned(), after: Some(e.clone()) });
                }
            }
            for (id, e) in was.iter().filter(|(i, _)| !now.contains_key(i)) {
                changes.push(Change { space, id: *id, before: Some(e.clone()), after: None });
            }
        }
        let tables = (!g.tables.same(&self.tables)).then(|| (g.tables, self.tables.clone()));
        if !changes.is_empty() || tables.is_some() {
            self.push(Step { label: g.label, changes, tables, next: g.next, space: self.space() });
        }
    }

    /// Entities touched by the open step.
    pub fn touched(&self) -> std::collections::BTreeSet<Id> {
        self.journal.open.iter().flat_map(|o| o.changes.iter().map(|c| c.id)).collect()
    }

    fn apply(&mut self, s: &Step, forward: bool) {
        self.touch();
        if forward {
            s.changes.iter().for_each(|c| drop(self.put(c.space, c.id, &c.after)));
        } else {
            s.changes.iter().rev().for_each(|c| drop(self.put(c.space, c.id, &c.before)));
        }
        match &s.tables {
            Some((a, b)) => self.tables = if forward { b.clone() } else { a.clone() },
            // Where it can be seen.
            None => self.switch(s.space),
        }
    }

    /// What `undo` would undo.
    pub fn last_step(&self) -> Option<&str> {
        self.journal.undo.last().map(|s| s.label.as_str())
    }
    pub fn undo(&mut self) -> Option<String> {
        self.commit();
        let s = self.journal.undo.pop()?;
        self.apply(&s, false);
        let l = s.label.clone();
        self.journal.redo.push(s);
        Some(l)
    }

    pub fn redo(&mut self) -> Option<String> {
        self.commit();
        let s = self.journal.redo.pop()?;
        self.apply(&s, true);
        let l = s.label.clone();
        self.journal.undo.push(s);
        Some(l)
    }

    /// Take off the last step in order to do it over. New entities get the same numbers as before.
    pub fn take_back(&mut self) -> Option<Taken> {
        self.commit();
        let step = self.journal.undo.pop()?;
        let t = Taken { revision: self.revision, next: self.next, step };
        self.apply(&t.step, false);
        self.next = t.step.next;
        Some(t)
    }

    /// Put it back as if nothing had happened. Nothing may have been committed since.
    pub fn put_back(&mut self, t: Taken) {
        self.rollback();
        self.apply(&t.step, true);
        (self.revision, self.next) = (t.revision, t.next);
        self.journal.undo.push(t.step);
    }

    pub fn can_undo(&self) -> bool {
        !self.journal.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.journal.redo.is_empty()
    }

    // ---- queries --------------------------------------------------------

    pub fn is_visible(&self, id: Id, e: &Entity) -> bool {
        self.tables.layer(e.props.layer).is_shown() && !self.tables.hidden.contains(&id)
    }
    /// Whether anything of it is drawn. Switching off the layer of a viewport takes away its frame,
    /// not what it shows.
    pub fn is_drawn(&self, id: Id, e: &Entity) -> bool {
        self.is_visible(id, e) || matches!(e.kind, Kind::Viewport(_)) && !self.tables.hidden.contains(&id)
    }
    /// Visible and on an unlocked layer.
    pub fn is_editable(&self, id: Id, e: &Entity) -> bool {
        self.is_visible(id, e) && !self.tables.layer(e.props.layer).locked
    }

    /// Whether commands may change it once it is chosen: also where its layer is only off.
    pub fn can_change(&self, id: Id, e: &Entity) -> bool {
        let l = self.tables.layer(e.props.layer);
        !l.frozen && !l.locked && !self.tables.hidden.contains(&id)
    }

    pub fn bbox_of(&self, k: &Kind) -> BBox {
        self.bbox_depth(k, 0)
    }

    fn bbox_depth(&self, k: &Kind, depth: u32) -> BBox {
        let Kind::Insert(i) = k else { return k.bbox() };
        let Some(b) = self.tables.blocks.get(&i.block) else { return k.bbox() };
        if depth > 16 {
            return BBox::EMPTY;
        }
        let m = i.transform(b.base);
        let body = b.entities.iter().fold(BBox::EMPTY, |a, e| {
            let c = self.bbox_depth(&e.kind, depth + 1);
            if c.is_empty() { a } else { a.union(&BBox::of(c.corners().map(|p| m.apply(p)))) }
        });
        attr_texts(b, i).iter().fold(body, |a, t| a.union(&BBox::of(t.corners())))
    }

    fn places<T>(&self, space: Space, ask: impl Fn(&Index) -> T) -> T {
        let mut p = self.places.lock().unwrap_or_else(PoisonError::into_inner);
        let Places { index, changed } = p.entry(space).or_default();
        let bbox = |e: &Entity| self.bbox_of(&e.kind);
        let all = self.objects(space);
        match index {
            Some(i) if i.fits(&self.tables.blocks, all.len(), changed.len()) => {
                changed.drain(..).for_each(|id| i.set(id, all.get(&id), bbox));
                ask(i)
            }
            _ => {
                changed.clear();
                ask(index.insert(Index::new(all.iter().map(|(i, e)| (*i, e)), &self.tables.blocks, bbox)))
            }
        }
    }

    /// Objects whose boxes meet `b`, in drawing order. The box of an arc includes its centre here.
    pub fn near(&self, b: &BBox) -> Vec<Id> {
        self.near_in(self.space(), b)
    }
    fn near_in(&self, space: Space, b: &BBox) -> Vec<Id> {
        self.stacked(self.places(space, |i| i.at(b)))
    }
    fn stacked(&self, mut v: Vec<Id>) -> Vec<Id> {
        if !self.tables.order.is_empty() {
            v.sort_by_key(|i| self.place(*i));
        }
        v
    }
    /// The same around a point. Where there are too many to tell apart, as in a large drawing seen
    /// from afar, only those nearer to it, and how near: looking at all of them would make the mouse slow.
    pub fn around(&self, p: Vec2, r: f64) -> (Vec<Id>, f64) {
        const CROWD: usize = 100;
        let few = |r: f64| self.places(self.space(), |i| i.few(&BBox::new(p, p).grow(r), CROWD));
        match (0..20).map(|n| r * 0.5f64.powi(n)).find_map(|r| Some((few(r)?, r))) {
            Some((v, r)) => (self.stacked(v), r),
            None => (self.near(&BBox::new(p, p).grow(r)), r),
        }
    }

    /// Objects of the model to be seen in a viewport.
    pub fn seen_in<'a>(&'a self, v: &'a Viewport) -> impl Iterator<Item = (Id, &'a Arc<Entity>)> {
        let all = self.objects(MODEL);
        let ids = if v.off { vec![] } else { self.near_in(MODEL, &v.seen()) };
        ids.into_iter().filter_map(|i| Some((i, all.get(&i)?))).filter(|(i, e)| self.is_visible(*i, e) && !v.frozen.contains(&e.props.layer))
    }

    /// XLINE and RAY, which are drawn anew for every view.
    pub fn rays(&self) -> Vec<Id> {
        let mut v = self.places(self.space(), |i| i.large().to_vec());
        v.retain(|i| self.get(*i).is_some_and(|e| matches!(e.kind, Kind::Ray { .. })));
        v
    }

    /// Extent of everything visible. Lines without end do not count.
    pub fn extents(&self) -> BBox {
        self.extents_in(self.space())
    }
    pub fn extents_in(&self, space: Space) -> BBox {
        if self.tables.hidden.is_empty() && self.tables.layers.values().all(Layer::is_shown) {
            return self.places(space, |i| i.boxes().filter(|b| !b.is_empty() && !b.is_endless()).fold(BBox::EMPTY, |a, b| a.union(b)));
        }
        self.objects(space)
            .iter()
            .filter(|(i, e)| self.is_visible(**i, e))
            .fold(BBox::EMPTY, |a, (_, e)| {
                let b = self.bbox_of(&e.kind);
                if b.is_empty() || b.is_endless() { a } else { a.union(&b) }
            })
    }

    /// Break an insert or dimension into simple entities, blocks in blocks included.
    pub fn expand(&self, e: &Entity) -> Vec<Entity> {
        let mut out = vec![];
        self.expand_into(e, &Transform::IDENTITY, 0, &mut out);
        out
    }

    fn expand_into(&self, e: &Entity, m: &Transform, depth: u32, out: &mut Vec<Entity>) {
        match &e.kind {
            Kind::Insert(i) => {
                let Some(b) = self.tables.blocks.get(&i.block) else { return };
                if depth > 16 {
                    return;
                }
                let t = i.transform(b.base).then(*m);
                for c in &b.entities {
                    let mut c = c.clone();
                    inherit(&mut c.props, &e.props);
                    self.expand_into(&c, &t, depth + 1, out);
                }
                out.extend(attr_texts(b, i).into_iter().map(|t| Entity {
                    props: e.props.clone(),
                    kind: Kind::Text(if *m == Transform::IDENTITY { t } else { t.transform(m) }),
                }));
            }
            Kind::Dimension(d) => {
                out.extend(d.parts().iter().map(|k| Entity { props: e.props.clone(), kind: k.transform(m) }))
            }
            Kind::Image(i) => {
                // The picture says more than its name.
                let n = if self.shows(i) { 1 } else { 2 };
                out.extend(i.transform(m).parts().into_iter().take(n).map(|kind| Entity { props: e.props.clone(), kind }))
            }
            k => out.push(Entity {
                props: e.props.clone(),
                kind: if *m == Transform::IDENTITY { k.clone() } else { k.transform(m) },
            }),
        }
    }

    fn shows(&self, i: &crate::picture::Image) -> bool {
        i.is_whole() && self.tables.pictures.get(&i.file).is_some_and(|p| p.is_known())
    }

    /// Images of an object, or in it, that have a picture to show.
    pub fn images_of(&self, e: &Entity) -> Vec<crate::picture::Image> {
        let mut out = vec![];
        self.images_into(e, &Transform::IDENTITY, 0, &mut out);
        out
    }
    fn images_into(&self, e: &Entity, m: &Transform, depth: u32, out: &mut Vec<crate::picture::Image>) {
        match &e.kind {
            Kind::Image(i) if self.shows(i) => out.push(i.transform(m)),
            Kind::Insert(i) if depth <= 16 => {
                let Some(b) = self.tables.blocks.get(&i.block) else { return };
                let t = i.transform(b.base).then(*m);
                b.entities.iter().for_each(|c| self.images_into(c, &t, depth + 1, out));
            }
            _ => {}
        }
    }

    /// Every image, those in blocks included.
    pub fn images(&self) -> impl Iterator<Item = &crate::picture::Image> {
        let inner = self.tables.blocks.values().flat_map(|b| &b.entities);
        self.everywhere().map(|x| x.2.as_ref()).chain(inner).filter_map(|e| if let Kind::Image(i) = &e.kind { Some(i) } else { None })
    }

    /// The files worth saving: those that belong to an image. All of them, when
    /// some image finds no file, since then the names may not be understood.
    pub fn used_pictures(&self) -> Pictures {
        let all = &self.tables.pictures;
        let mut any = false;
        let mut used = std::collections::BTreeSet::new();
        for i in self.images() {
            any = true;
            match all.get(&i.file) {
                Some(p) => used.insert(p.name.clone()),
                None => return all.clone(),
            };
        }
        if !any {
            return Pictures::default();
        }
        Pictures { files: all.files.iter().filter(|p| used.contains(&p.name)).cloned().collect(), ..all.clone() }
    }

    /// Connection points of a symbol, in drawing coordinates.
    pub fn pins_of(&self, i: &Insert) -> Vec<Vec2> {
        let Some(b) = self.tables.blocks.get(&i.block) else { return vec![] };
        let m = i.transform(b.base);
        b.pins.iter().map(|p| m.apply(*p)).collect()
    }

    /// Curves for snapping, picking and boundaries.
    pub fn curves_of(&self, e: &Entity) -> Vec<Curve> {
        match &e.kind {
            Kind::Insert(_) | Kind::Dimension(_) | Kind::Image(_) => self.expand(e).iter().flat_map(|x| x.kind.curves()).collect(),
            k => k.curves(),
        }
    }

    /// Distance from `p`, or `None` when farther than `r`.
    pub fn hit(&self, e: &Entity, p: Vec2, r: f64) -> Option<f64> {
        if !self.bbox_of(&e.kind).grow(r).contains(p) {
            return None;
        }
        let near = |d: f64| (d <= r).then_some(d);
        match &e.kind {
            Kind::Point { p: q } => near(p.dist(*q)),
            Kind::Text(t) => {
                let c = t.corners();
                let inside = point_in_loops(p, &[c.to_vec()]);
                let d = (0..4).map(|i| dist_to_segment(p, c[i], c[(i + 1) % 4])).fold(f64::MAX, f64::min);
                if inside { Some(r * 0.5) } else { near(d) }
            }
            Kind::Hatch(h) => {
                let loops: Vec<_> = h.loops.iter().map(|l| loop_points(l, r.max(1e-6))).collect();
                // Picked after anything drawn on top of it.
                if point_in_loops(p, &loops) { Some(r * 0.95) } else { None }
            }
            Kind::Insert(_) | Kind::Dimension(_) | Kind::Image(_) => {
                self.expand(e).iter().filter_map(|x| self.hit(x, p, r)).min_by(f64::total_cmp)
            }
            k => k
                .curves()
                .iter()
                .filter(|c| c.bbox().grow(r).contains(p))
                .filter_map(|c| near(c.project(p).1.dist(p)))
                .min_by(f64::total_cmp),
        }
    }

    /// Nearest visible entity within `r`; later entities win ties.
    pub fn pick(&self, p: Vec2, r: f64, filter: impl Fn(Id, &Entity) -> bool) -> Option<Id> {
        self.pick_all(p, r, filter).first().copied()
    }

    /// All of them, in the order in which one would be picked.
    pub fn pick_all(&self, p: Vec2, r: f64, filter: impl Fn(Id, &Entity) -> bool) -> Vec<Id> {
        let find = |ids: Vec<Id>, r: f64| -> Vec<(f64, Id)> {
            let hit = |id: Id| Some((self.hit(self.get(id).filter(|e| self.is_visible(id, e) && filter(id, e))?, p, r)?, id));
            ids.into_iter().filter_map(hit).collect()
        };
        let (ids, mut close) = self.around(p, r);
        let mut hits = find(ids, close);
        // None of the nearest will do, so one farther away may.
        while hits.is_empty() && close < r {
            close = (close * 2.0).min(r);
            hits = find(self.near(&BBox::new(p, p).grow(close)), close);
        }
        hits.reverse();
        let least = hits.iter().map(|h| h.0).fold(f64::INFINITY, f64::min);
        // Differences that come from rounding do not count.
        hits.sort_by_key(|h| ((h.0 - least) / (r * 1e-6)) as u64);
        hits.into_iter().map(|h| h.1).collect()
    }

    /// Window (`crossing == false`: fully inside) or crossing selection.
    pub fn pick_box(&self, b: BBox, crossing: bool) -> Vec<Id> {
        let mut v = self.near(&b);
        v.retain(|i| self.get(*i).is_some_and(|e| self.is_editable(*i, e) && self.in_box(e, &b, crossing)));
        v
    }

    /// Whether any of its lines, letters or areas is in the box.
    pub fn touches(&self, e: &Entity, b: &BBox) -> bool {
        self.in_box(e, b, true)
    }
    fn in_box(&self, e: &Entity, b: &BBox, crossing: bool) -> bool {
        let eb = self.bbox_of(&e.kind);
        if eb.is_empty() || !eb.intersects(b) {
            return false;
        }
        if b.contains_box(&eb) {
            return true;
        }
        if !crossing {
            return false;
        }
        let tol = b.size().len().max(1e-9) * 1e-3;
        self.expand(e).iter().any(|x| match &x.kind {
            Kind::Point { p } => b.contains(*p),
            Kind::Text(t) => {
                let c = t.corners();
                (0..4).any(|i| b.hits_segment(c[i], c[(i + 1) % 4])) || point_in_loops(b.center(), &[c.to_vec()])
            }
            k => {
                k.curves().iter().any(|c| c.flatten(tol).windows(2).any(|w| b.hits_segment(w[0], w[1])))
                    || matches!(k, Kind::Hatch(h) if point_in_loops(b.center(), &h.loops.iter().map(|l| loop_points(l, tol)).collect::<Vec<_>>()))
            }
        })
    }
}

/// Attribute texts of an insert, kept upright whatever its rotation.
pub fn attr_texts(b: &Block, i: &Insert) -> Vec<Text> {
    let m = i.transform(b.base);
    b.attdefs
        .iter()
        .filter_map(|a| {
            let mut t = a.text.clone();
            t.content = i.attr(&a.tag).unwrap_or(&a.text.content).to_string();
            if t.content.is_empty() {
                return None;
            }
            // Turn around the middle of the text, so that it keeps its distance to the symbol.
            let c = t.corners();
            let mid = c[0].mid(c[2]);
            let t = t.transform(&m);
            let r = readable_angle(t.rotation);
            if signed_angle(t.rotation - r).abs() > 1e-6 {
                return Some(Kind::Text(t).transform(&Transform::rotate(std::f64::consts::PI).about(m.apply(mid)))).and_then(
                    |k| if let Kind::Text(t) = k { Some(t) } else { None },
                );
            }
            Some(t)
        })
        .collect()
}

/// ByBlock properties and layer 0 take the insert's values.
pub fn inherit(child: &mut Props, parent: &Props) {
    if child.color == Color::ByBlock {
        child.color = parent.color;
    }
    if child.linetype == LinetypeRef::ByBlock {
        child.linetype = parent.linetype.clone();
    }
    if child.layer == LayerId(0) {
        child.layer = parent.layer;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(x: f64) -> Kind {
        Kind::Line { a: vec2(x, 0.0), b: vec2(x, 10.0) }
    }

    #[test]
    fn picking_in_a_crowd() {
        // 40 000 lines a tenth apart: within 50 of a point there are far too many to look at.
        let mut d = Document::new();
        (0..40_000).for_each(|i| {
            let a = vec2((i % 200) as f64 * 0.1, (i / 200) as f64);
            d.add(Kind::Line { a, b: a + vec2(0., 0.5) });
        });
        let p = vec2(10.02, 100.2);
        assert_eq!(d.pick(p, 50., |_, _| true), Some(100 * 200 + 100 + 1));
        assert!(d.around(p, 50.).0.len() <= 100);
        // One that is wanted is found wherever it is.
        let c = d.add(Kind::Circle { c: vec2(30., 100.), r: 1. });
        assert_eq!(d.pick(p, 50., |_, e| matches!(e.kind, Kind::Circle { .. })), Some(c));
        let s = crate::snap::find(&d, p, 50., crate::snap::SnapModes::default(), None, &[]).unwrap();
        assert!(s.p.near(vec2(10., 100.25), 1e-9), "{s:?}");
    }

    #[test]
    fn changes_are_taken_back_unless_changed_again() {
        let mut d = Document::new();
        let (a, b) = (d.add(line(1.0)), d.add(line(2.0)));
        let was = d.get(a).cloned();
        d.set_kind(a, line(5.0));
        let v = [Swap { space: MODEL, id: a, was, is: d.get(a).cloned() }, Swap { space: MODEL, id: b, was: None, is: d.get(b).cloned() }];
        assert!(d.can_swap(&v, true) && !d.can_swap(&v, false));
        d.begin("back");
        d.swap(&v, true);
        d.commit();
        assert!(d.len() == 1 && d.get(a).unwrap().kind == line(1.0) && d.can_swap(&v, false));
        d.undo();
        assert!(d.len() == 2 && d.can_swap(&v, true));
        d.set_kind(b, line(3.0));
        assert!(!d.can_swap(&v, true) && !d.can_swap(&v, false));
    }

    #[test]
    fn a_copy_gets_its_numbers_and_order_back() {
        let mut d = Document::new();
        let v = [1.0, 2.0, 3.0, 4.0].map(|x| d.add(line(x)));
        d.remove(v[1]);
        d.stack(&[v[3]], &Stack::Back);
        let mut o = Document::new();
        for (_, e) in d.iter() {
            o.insert((**e).clone());
        }
        assert!(!o.renumber(&[1, 2]) && !o.renumber(&[1, 1, 2]) && o.renumber(&d.all_ids()));
        let all = |d: &Document| d.iter().map(|(i, e)| (i, e.clone())).collect::<Vec<_>>();
        assert!(all(&o) == all(&d) && o.ids().eq([1, 3, 4]) && o.add(line(9.0)) == 5);
        assert_eq!(o.iter().last().unwrap().0, 5);
    }

    #[test]
    fn undo_redo() {
        let mut d = Document::new();
        d.begin("a");
        let i = d.add(line(1.0));
        d.commit();
        d.begin("b");
        d.set_kind(i, line(2.0));
        d.add(line(3.0));
        d.tables_mut().add_layer(Layer::new("walls"));
        d.commit();
        assert_eq!(d.undo().as_deref(), Some("b"));
        assert_eq!((d.len(), d.tables().layers.len()), (1, 1));
        assert_eq!(d.get(i).unwrap().kind, line(1.0));
        d.undo();
        assert!(d.is_empty() && d.undo().is_none());
        d.redo();
        d.redo();
        assert_eq!((d.len(), d.tables().layers.len()), (2, 2));
        assert_eq!(d.get(i).unwrap().kind, line(2.0));
    }

    #[test]
    fn layouts_have_objects_and_a_sheet_of_their_own() {
        let mut d = Document::new();
        d.add(line(1.0));
        d.tables_mut().settings.scale = 50.0;
        let (revision, undo) = (d.revision(), d.can_undo());
        d.begin("new");
        let a = d.add_layout("A", (841.0, 594.0));
        d.switch(a);
        d.add(line(2.0));
        d.add(line(3.0));
        assert!(d.commit());
        assert_eq!((d.len(), d.total(), d.settings().scale, d.settings().paper), (2, 3, 1.0, (841.0, 594.0)));
        let ids = d.all_ids();
        assert_eq!(ids, [1, 2, 3]);
        assert!(d.get(1).is_none() && d.lookup(1).unwrap().0 == MODEL && d.lookup(3).unwrap().0 == a);
        // To and fro is no step and no change.
        let at = d.revision();
        d.begin("switch");
        d.switch(MODEL);
        assert!(!d.commit());
        assert_eq!((d.revision(), d.settings().scale, d.len(), d.extents().max.x), (at, 50.0, 1, 1.0));
        assert_eq!(d.extents_in(a).max.x, 3.0);
        // Undo takes the layout away, and redo brings it back with everything on it.
        d.undo();
        assert_eq!((d.space(), d.total(), d.tables().layouts.len(), d.can_undo()), (MODEL, 1, 0, undo));
        assert!(d.revision() != revision);
        d.redo();
        assert_eq!((d.total(), d.count_in(a), d.paper_of(a)), (3, 2, (841.0, 594.0)));
        // A copy is independent.
        d.begin("copy");
        let b = d.copy_layout(a, "B").unwrap();
        d.switch(b);
        let first = d.ids().next().unwrap();
        d.remove(first);
        d.commit();
        assert_eq!((d.count_in(a), d.count_in(b), d.paper_of(b)), (2, 1, (841.0, 594.0)));
        d.begin("remove");
        d.remove_layout(b);
        d.commit();
        assert_eq!((d.space(), d.total()), (MODEL, 3));
        d.undo();
        assert_eq!((d.space(), d.total()), (b, 4));
    }

    #[test]
    fn window_and_crossing() {
        let mut d = Document::new();
        d.add(line(1.0));
        d.add(Kind::Circle { c: vec2(5.0, 5.0), r: 4.0 });
        let b = BBox::new(vec2(0.0, -1.0), vec2(2.0, 11.0));
        assert_eq!(d.pick_box(b, false).len(), 1);
        assert_eq!(d.pick_box(b, true).len(), 2);
        // Entirely inside the circle: touches nothing.
        assert!(d.pick_box(BBox::new(vec2(4.0, 4.0), vec2(6.0, 6.0)), true).is_empty());
    }

    #[test]
    fn recursive_block_is_harmless() {
        let mut d = Document::new();
        let ins = Kind::Insert(Insert { block: "A".into(), pos: vec2(1.0, 0.0), sx: 1.0, sy: 1.0, rotation: 0.0, attrs: vec![] });
        let b = Block { base: Vec2::ZERO, entities: vec![Entity { props: Props::default(), kind: ins.clone() }], ..Block::default() };
        d.tables_mut().blocks.insert("A".into(), Arc::new(b));
        d.add(ins);
        assert!(d.extents().is_empty());
        assert!(d.expand(d.iter().next().unwrap().1).is_empty());
    }
}

#[cfg(test)]
mod pending_tests {
    use super::*;

    #[test]
    fn a_suspended_step_leaves_no_trace() {
        let line = |x: f64| Kind::Line { a: vec2(0., 0.), b: vec2(x, 0.) };
        let mut d = Document::new();
        let a = d.add(line(1.0));
        let r0 = d.revision();
        d.begin("x");
        d.set_kind(a, line(2.0));
        let b = d.add(line(3.0));
        d.tables_mut().add_layer(Layer::new("L"));
        let r1 = d.revision();
        let p = d.suspend().unwrap();
        assert_eq!((d.revision(), d.len(), d.tables().layers.len()), (r0, 1, 1));
        assert_eq!(d.get(a).unwrap().kind, line(1.0));
        // Another try gets the same id but never the same revision.
        d.begin("y");
        assert_eq!(d.add(line(9.0)), b);
        assert!(d.revision() > r1);
        d.rollback();
        d.resume(p);
        assert_eq!((d.revision(), d.get(b).unwrap().kind.clone()), (r1, line(3.0)));
        assert!(d.commit() && d.undo().is_some());
        assert_eq!((d.len(), d.tables().layers.len()), (1, 1));
    }
}

#[cfg(test)]
mod place_tests {
    use super::*;

    /// Whatever happens to a drawing, asking for a place gives what looking at everything gives.
    #[test]
    fn places_follow_every_change() {
        let mut r = 11u64;
        let mut next = |n: u64| {
            r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (r >> 33) % n
        };
        let mut d = Document::new();
        let block = |w: f64| Arc::new(Block { entities: vec![Entity { props: Props::default(), kind: Kind::Line { a: vec2(0., 0.), b: vec2(w, 1.) } }], ..Block::default() });
        d.tables_mut().blocks.insert("B".into(), block(5.0));
        d.add_layout("A1", (841.0, 594.0));
        let (mut group, mut pending) = (None, None);
        for step in 0..6000 {
            let p = vec2(next(1000) as f64, next(1000) as f64 - 500.0);
            let kind = match next(6) {
                0 => Kind::Insert(Insert::new("B", p)),
                1 => Kind::Arc { c: p, r: 50.0, start: 1.4, sweep: 0.3 },
                2 => Kind::Line { a: p, b: p * -30.0 },
                3 => Kind::Text(Text::new(p, 3.0, "")),
                _ => Kind::Line { a: p, b: p + vec2(9., 4.) },
            };
            let some = next(d.last_id().unwrap_or(1) + 1);
            match next(45) {
                0..=17 => drop(d.add(kind)),
                18..=23 => d.set_kind(some, kind),
                24..=26 => d.remove(some),
                27 => d.begin("x"),
                28 => drop(d.commit()),
                29 if group.is_none() => drop(d.undo()),
                30 if group.is_none() => drop(d.redo()),
                31 => d.rollback(),
                32 if d.is_open() && pending.is_none() => pending = d.suspend(),
                33 => drop(d.tables_mut().blocks.insert("B".into(), block(next(60) as f64))),
                34 if group.is_none() && pending.is_none() => group = Some(d.group("g")),
                40 | 41 => {
                    let other = next(d.last_id().unwrap_or(1) + 1);
                    let to = [Stack::Front, Stack::Back, Stack::Above(vec![other]), Stack::Under(vec![other])][next(4) as usize].clone();
                    d.stack(&[some, some / 2], &to);
                }
                43 => d.switch(next(2) as Space),
                42 => d.tables_mut().hidden = if next(3) == 0 { [some].into() } else { BTreeSet::new() },
                35 => group.take().into_iter().for_each(|g| d.end_group(g, step % 2 == 0)),
                _ => {}
            }
            if let Some(p) = pending.take() {
                d.resume(p);
            }
            if step % 3 == 0 {
                let b = BBox::new(p, p + vec2(next(80) as f64, next(900) as f64));
                let reach = |e: &Entity| match &e.kind {
                    Kind::Arc { c, .. } => d.bbox_of(&e.kind).union(&BBox::new(*c, *c)),
                    k => d.bbox_of(k),
                };
                let all: Vec<Id> = d.iter().filter(|(_, e)| reach(e).intersects(&b)).map(|(i, _)| i).collect();
                assert_eq!(d.near(&b), all, "step {step}");
                let whole = d.iter().filter(|(i, e)| d.is_visible(*i, e)).map(|(_, e)| d.bbox_of(&e.kind)).filter(|b| !b.is_empty()).fold(BBox::EMPTY, |a, b| a.union(&b));
                assert_eq!(d.extents(), whole);
            }
        }
        assert!(d.len() > 500);
    }
}

/// An object of a drawing in another unit. What dimensions say stays, as nobody has changed it.
/// Inserts only move, for the block itself changes.
pub fn in_unit(e: &mut Entity, k: f64) {
    match &mut e.kind {
        Kind::Insert(i) => i.pos = i.pos * k,
        Kind::Dimension(d) => {
            **d = d.transform(&Transform::scale(k, k));
            d.style.scale *= k;
            d.style.factor /= k;
        }
        o => *o = o.transform(&Transform::scale(k, k)),
    }
}
