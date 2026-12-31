//! Sheets on which views of the model are put together for printing.
use crate::document::{Id, LayerId};
use crate::geom::*;
use serde::{Deserialize, Serialize};
use std::f64::consts::FRAC_PI_2;

/// Where objects lie: in the model, or on one of the layouts.
pub type Space = u32;
pub const MODEL: Space = 0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub id: Space,
    pub name: String,
    /// Sheet size in mm. For the layout one is on, the settings have it.
    pub paper: (f64, f64),
}

/// A window from a layout into the model. Its sides stay parallel to those of the sheet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Viewport {
    pub center: Vec2,
    pub width: f64,
    pub height: f64,
    /// Point of the model in the middle.
    pub target: Vec2,
    /// 50 for 1:50.
    pub scale: f64,
    /// By how much the model appears turned.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub turn: f64,
    /// Layers that do not show in this one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frozen: Vec<LayerId>,
    /// Nothing but the frame.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// Scales a view is given when it has to fit.
pub const SCALES: [f64; 24] = [
    0.1, 0.2, 0.5, 1., 2., 5., 10., 20., 25., 30., 40., 50., 75., 100., 150., 200., 250., 300., 400., 500., 600., 1000., 2500., 5000.,
];

impl Viewport {
    /// Shows all of `area` in the largest usual scale.
    pub fn fit(frame: BBox, area: &BBox) -> Viewport {
        let (d, a) = (frame.size(), if area.is_empty() { BBox::new(Vec2::ZERO, Vec2::ZERO) } else { *area });
        let need = (a.size().x / d.x).max(a.size().y / d.y);
        let scale = SCALES.iter().copied().find(|s| *s >= need * (1.0 - 1e-9)).unwrap_or(need);
        let scale = if need > 0.0 { scale } else { 1.0 };
        Viewport { center: frame.center(), width: d.x, height: d.y, target: a.center(), scale, turn: 0.0, frozen: vec![], off: false }
    }

    pub fn frame(&self) -> BBox {
        let d = vec2(self.width, self.height) * 0.5;
        BBox { min: self.center - d, max: self.center + d }
    }

    /// From the model to the sheet.
    pub fn map(&self) -> Transform {
        let k = 1.0 / self.scale;
        Transform::translate(-self.target).then(Transform::rotate(self.turn)).then(Transform::scale(k, k)).then(Transform::translate(self.center))
    }

    /// From the sheet to the model.
    pub fn back(&self) -> Transform {
        Transform::translate(-self.center).then(Transform::scale(self.scale, self.scale)).then(Transform::rotate(-self.turn)).then(Transform::translate(self.target))
    }

    /// The point of the model that shows at a place of the sheet.
    pub fn model(&self, p: Vec2) -> Vec2 {
        self.target + (p - self.center).rotate(-self.turn) * self.scale
    }

    /// A part of the model that holds everything to be seen.
    pub fn seen(&self) -> BBox {
        BBox::of(self.frame().corners().map(|p| self.model(p)))
    }

    /// Moved, and larger or smaller, at the same scale. Quarter turns take the view along.
    pub fn transform(&self, m: &Transform) -> Viewport {
        let k = m.scale_factor();
        let quarters = (m.dir(vec2(1.0, 0.0)).angle() / FRAC_PI_2 * if m.det() < 0.0 { 0.0 } else { 1.0 }).round();
        let whole = m.det() > 0.0 && signed_angle(m.dir(vec2(1.0, 0.0)).angle() - quarters * FRAC_PI_2).abs() < 1e-9;
        let quarters = if whole { quarters } else { 0.0 };
        let (w, h) = if quarters.rem_euclid(2.0) == 1.0 { (self.height, self.width) } else { (self.width, self.height) };
        Viewport { center: m.apply(self.center), width: w * k, height: h * k, turn: signed_angle(self.turn + quarters * FRAC_PI_2), ..self.clone() }
    }

    /// Another frame; what it shows stays where it is on the sheet.
    pub fn reframed(&self, b: BBox) -> Viewport {
        Viewport { target: self.model(b.center()), center: b.center(), width: b.size().x, height: b.size().y, ..self.clone() }
    }

    pub fn is_valid(&self) -> bool {
        let v = [self.width, self.height, self.scale, self.turn, self.target.x, self.target.y];
        v.iter().all(|x| x.is_finite() && x.abs() < 1e15) && self.width > 1e-6 && self.height > 1e-6 && self.scale > 0.0
    }
}

/// A new name next to `taken`: `A1`, `A1 (2)`.
pub fn free_name(name: &str, taken: &[Layout]) -> String {
    let used = |n: &str| taken.iter().any(|l| l.name.to_lowercase() == n.to_lowercase());
    std::iter::once(name.to_string()).chain((2..).map(|i| format!("{name} ({i})"))).find(|n| !used(n)).unwrap_or_default()
}

/// Objects of a layout, wherever one is.
pub type Placed<'a> = (Space, Id, &'a std::sync::Arc<crate::entity::Entity>);
