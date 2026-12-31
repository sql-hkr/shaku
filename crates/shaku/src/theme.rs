//! The two colour schemes of the window, dark and light.
use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke};
use serde::{Deserialize, Serialize};
use shaku_core::Rgb;
use shaku_render::Look;

/// Radius of corners.
pub const RADIUS: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hex(pub Color32);

const fn rgb(v: u32) -> Hex {
    Hex(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}
impl std::ops::Deref for Hex {
    type Target = Color32;
    fn deref(&self) -> &Color32 {
        &self.0
    }
}

macro_rules! theme {
    ($($(#[$m:meta])* $f:ident),* $(,)?) => {
        #[derive(Clone, Debug, PartialEq)]
        pub struct Theme {
            pub dark: bool,
            $($(#[$m])* pub $f: Hex,)*
        }
        impl Theme {
            #[cfg(test)]
            const fn table() -> &'static [&'static str] {
                &[$(stringify!($f)),*]
            }
            fn build(dark: bool, c: [u32; 30]) -> Theme {
                let mut i = 0;
                let mut next = || { i += 1; rgb(c[i - 1]) };
                Theme { dark, $($f: next(),)* }
            }
        }
    };
}

theme! {
    /// Ribbon, tabs and status bar.
    window,
    panel,
    /// Text fields and buttons.
    field,
    text,
    dim,
    border,
    /// Whatever is switched on or selected, and the lettering on it.
    accent, accent_ink,
    hover, hover_ink,
    icon, icon_accent,
    error, warning, ok,
    canvas,
    /// Lines of colour 7, white or black.
    ink,
    grid_minor, grid_major,
    axis_x, axis_y,
    crosshair,
    snap,
    /// Rubber band and the drawing being placed.
    rubber,
    selection,
    grip,
    window_box, crossing_box,
    sheet,
    tooltip,
}

#[rustfmt::skip]
impl Theme {
    pub fn dark() -> Theme {
        Theme::build(true, [
        0x1b1d21, 0x22252a, 0x2c3037, 0xe4e6ea, 0x9299a5, 0x3a3f48, 0x2f6fde, 0xffffff, 0x3a414c, 0xffffff,
        0xd5d9e0, 0x5aa2ff, 0xff6b6b, 0xf5c04f, 0x58c98b, 0x000000, 0xffffff, 0x15181c, 0x262b32, 0x8c2f2f,
        0x2f7d3b, 0xd8dde6, 0x4be38a, 0x5aa2ff, 0x5aa2ff, 0x2f6fde, 0x4a90ff, 0x4be38a, 0x3a3f48, 0x2c3037])
    }
    pub fn light() -> Theme {
        Theme::build(false, [
        0xeceef1, 0xf7f8fa, 0xffffff, 0x1d2127, 0x626a76, 0xc4c9d1, 0x1f62d0, 0xffffff, 0xd9e4f8, 0x10131a,
        0x2b313a, 0x1f62d0, 0xc62828, 0x9a6200, 0x1d7f45, 0xffffff, 0x000000, 0xeef0f3, 0xd6dae1, 0xd98080,
        0x7ab787, 0x20242b, 0x0b8f47, 0x1f62d0, 0x1f62d0, 0x1f62d0, 0x1f62d0, 0x0b8f47, 0xb6bcc6, 0xffffff])
    }
}

impl Theme {
    pub fn title(&self) -> &'static str {
        if self.dark { t!("Dark") } else { t!("Light") }
    }

    /// Colours of the drawing itself.
    pub fn look(&self) -> Look {
        let c = |h: Hex| Rgb(h.r(), h.g(), h.b());
        Look { background: c(self.canvas), foreground: c(self.ink), mono: false }
    }

    pub fn apply(&self, ctx: &egui::Context) {
        ctx.set_theme(if self.dark { egui::Theme::Dark } else { egui::Theme::Light });
        let base = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        let r = CornerRadius::same(RADIUS);
        let line = |c: Hex| Stroke::new(1.0, c.0);
        let set = |w: &mut egui::style::WidgetVisuals, bg: Hex, edge: Hex, ink: Hex| {
            (w.bg_fill, w.weak_bg_fill, w.bg_stroke, w.fg_stroke) = (bg.0, bg.0, line(edge), line(ink));
            (w.corner_radius, w.expansion) = (r, 0.0);
        };
        let mut v = base;
        set(&mut v.widgets.noninteractive, self.panel, self.border, self.text);
        set(&mut v.widgets.inactive, self.field, self.border, self.text);
        set(&mut v.widgets.hovered, self.hover, self.border, self.hover_ink);
        set(&mut v.widgets.active, self.accent, self.accent, self.accent_ink);
        set(&mut v.widgets.open, self.hover, self.border, self.hover_ink);
        v.selection.bg_fill = self.accent.0;
        v.selection.stroke = line(self.accent_ink);
        v.weak_text_color = Some(self.dim.0);
        v.hyperlink_color = self.icon_accent.0;
        v.faint_bg_color = self.field.0;
        v.extreme_bg_color = self.field.0;
        v.warn_fg_color = self.warning.0;
        v.error_fg_color = self.error.0;
        (v.window_fill, v.panel_fill, v.window_stroke) = (self.panel.0, self.window.0, line(self.border));
        (v.window_corner_radius, v.menu_corner_radius) = (r, r);
        // Blinking would draw the whole window twice a second, all day.
        v.text_cursor.blink = false;
        ctx.all_styles_mut(|s| {
            s.visuals = v.clone();
            use egui::TextStyle::*;
            for (style, size) in [(Small, 10.5), (Body, 13.0), (Button, 13.0), (Heading, 17.0)] {
                s.text_styles.insert(style, egui::FontId::proportional(size));
            }
            s.text_styles.insert(Monospace, egui::FontId::monospace(13.0));
            // What opens is there at once.
            s.animation_time = 0.0;
            s.spacing.item_spacing = egui::vec2(6.0, 4.0);
            s.spacing.button_padding = egui::vec2(7.0, 3.0);
            s.spacing.menu_margin = Margin::same(5);
            s.spacing.interact_size.y = 22.0;
        });
    }
}

/// Kept by name, as in the settings of earlier versions, which had more themes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    one: String,
}

impl Default for Choice {
    fn default() -> Self {
        Choice::of(true)
    }
}

impl Choice {
    pub fn of(dark: bool) -> Choice {
        Choice { one: if dark { "Dark" } else { "Light" }.into() }
    }
    pub fn current(&self) -> Theme {
        if self.one == "Light" { Theme::light() } else { Theme::dark() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Hex, b: Hex) -> f64 {
        let lum = |c: Hex| {
            let f = |v: u8| {
                let v = v as f64 / 255.0;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
        };
        let (a, b) = (lum(a), lum(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn everything_is_readable() {
        assert_eq!(Theme::table().len(), 30);
        for t in [Theme::dark(), Theme::light()] {
            for (n, a, b, min) in [
                ("text", t.text, t.window, 7.0),
                ("text on panel", t.text, t.panel, 7.0),
                ("text on field", t.text, t.field, 7.0),
                ("dim", t.dim, t.window, 4.5),
                ("dim on panel", t.dim, t.panel, 4.5),
                ("accent", t.accent_ink, t.accent, 4.5),
                ("hover", t.hover_ink, t.hover, 4.5),
                ("error", t.error, t.panel, 4.5),
                ("tooltip", t.text, t.tooltip, 4.5),
                ("ink", t.ink, t.canvas, 7.0),
                ("selection", t.selection, t.canvas, 3.0),
                ("crosshair", t.crosshair, t.canvas, 4.5),
            ] {
                assert!(contrast(a, b) >= min, "{}: {n} {:.1}", t.title(), contrast(a, b));
            }
        }
    }

    #[test]
    fn dark_unless_light_was_chosen() {
        assert_eq!(Choice::default().current().canvas.0, Color32::BLACK);
        // Themes that are gone, and settings that still have a list of imported ones.
        let c = |s: &str| serde_json::from_str::<Choice>(s).unwrap().current().dark;
        assert!(c(r#"{"one":"Shaku","imported":[]}"#) && c(r#"{"one":"Dark"}"#) && c("{}"));
        assert!(!c(r#"{"one":"Light","imported":[{"name":"x"}]}"#) && !Choice::of(false).current().dark);
    }
}
