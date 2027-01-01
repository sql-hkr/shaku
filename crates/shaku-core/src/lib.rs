//! Geometry, drawing model and editing operations. No I/O and no GUI.
pub mod boundary;
pub mod compare;
pub mod curve;
pub mod dimension;
pub mod document;
pub mod edit;
pub mod entity;
pub mod geom;
pub mod hatch;
mod index;
pub mod layout;
pub mod near;
pub mod openings;
pub mod overlap;
pub mod picture;
pub mod prof;
pub mod reshape;
pub mod snap;
pub mod style;
pub mod walls;

pub use curve::Curve;
pub use dimension::{Arrow, DimKind, DimStyle, Dimension};
pub use document::{AttDef, Block, Document, Id, Layer, LayerId, Settings, Stack, Swap, Tables, in_unit};
pub use entity::{
    Entity, HAlign, Hatch, HatchFill, Insert, Kind, PVertex, Polyline, Props, Spline, Text, TextFont, VAlign,
};
pub use geom::{BBox, EPS, Transform, Vec2, vec2};
pub use layout::{Layout, MODEL, Space, Viewport};
pub use picture::{Blob, Image, Picture, Pictures};
pub use style::{Color, Linetype, LinetypeRef, Rgb};
