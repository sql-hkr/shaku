#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
/// A text in the language chosen.
macro_rules! t {
    ($s:literal) => {
        shaku_engine::tr($s)
    };
}

mod app;
mod canvas;
mod compare;
mod connect;
mod gpu;
mod icons;
mod live;
mod menu;
mod panels;
mod places;
mod print;
mod prof;
mod scene;
mod start;
mod status;
mod theme;
mod ui;

use eframe::egui;

/// Anti-aliasing of the drawing.
const SAMPLES: u16 = 4;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let trace = shaku_host::cli::profile(&mut args);
    if let Some(code) = shaku_host::cli::main(&args) {
        if let Some(p) = trace {
            shaku_host::cli::save_trace(&p);
        }
        std::process::exit(code);
    }
    let (mut files, mut lang, mut shot, mut size, mut software) = (vec![], None, app::Shot::default(), [1440.0, 900.0], false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--lang" => lang = it.next().cloned(),
            start::SOFTWARE => software = true,
            // For pictures of the window; see docs/DESIGN.md.
            "--shot" => shot.file = it.next().map(Into::into),
            "--film" => shot.film = it.next().map(Into::into),
            "--keys" => shot.keys = it.next().map(|s| s.split(' ').map(String::from).collect()).unwrap_or_default(),
            "--do" => shot.script = it.next().cloned().unwrap_or_default(),
            "--size" => {
                let v: Vec<f32> = it.next().map(|s| s.split('x').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
                if let [w, h] = v[..] {
                    size = [w, h];
                }
            }
            // macOS passes a process number to apps started from the Finder.
            s if s.starts_with("-psn") => {}
            s => files.push(s.into()),
        }
    }
    // On macOS the icon belongs to the app, in all its sizes. An empty one keeps egui from putting its own there.
    let icon = if cfg!(target_os = "macos") { egui::IconData::default() } else { eframe::icon_data::from_png_bytes(include_bytes!("../icon/icon.png")).unwrap_or_default() };
    // Windows puts a new window a little to the right and down, so that on many screens the command line ends up below the
    // edge. Only the first start: after that the size of the last time counts.
    let maximized = cfg!(windows) && !shot.on();
    let (ask, chosen) = (!shot.on(), lang.clone());
    let (mut parts, mut why) = (Some((lang, shot, trace)), None);
    for (backends, samples) in start::ways(software) {
        let mut options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_icon(icon.clone()).with_title("Shaku").with_app_id("shaku").with_inner_size(size).with_min_inner_size([760.0, 480.0]).with_maximized(maximized),
            multisampling: samples,
            depth_buffer: gpu::DEPTH,
            persist_window: ask,
            ..Default::default()
        };
        start::draw_with(&mut options, backends, software);
        let app = |cc: &eframe::CreationContext| {
            let (lang, shot, trace) = parts.take().ok_or("started twice")?;
            Ok(Box::new(app::App::new(cc, samples, &files, lang, shot, trace)) as Box<dyn eframe::App>)
        };
        let Err(e) = eframe::run_native("Shaku", options, Box::new(app)) else { return };
        // The first reason is the one that matters: the other ways are only there in case of it.
        why.get_or_insert(e.to_string());
        if parts.is_none() {
            break;
        }
    }
    let why = why.unwrap_or_default();
    eprintln!("shaku: {why}");
    if ask {
        start::failed(&why, chosen.as_deref(), software, &args);
    }
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_can_be_read() {
        let i = eframe::icon_data::from_png_bytes(include_bytes!("../icon/icon.png")).unwrap();
        assert_eq!((i.width, i.height), (256, 256));
        // Clear corners, and the square blue on the left and green on the right.
        let at = |x: usize, y: usize| <[u8; 4]>::try_from(&i.rgba[4 * (y * 256 + x)..][..4]).unwrap();
        let (left, right) = (at(88, 180), at(168, 180));
        assert!(at(0, 0)[3] == 0 && left[2] > left[1] && right[1] > right[2], "{left:?} {right:?}");
    }
}
