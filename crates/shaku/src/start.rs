//! When there is no window to say anything in, because the graphics cannot be used.
use eframe::egui_wgpu::{WgpuSetup, wgpu};
use shaku_engine::{i18n, m};
use std::sync::Arc;

/// Draws with the processor: the system's own means for a computer without a graphics card.
pub const SOFTWARE: &str = "--software";

/// Windows always has such a device and Ubuntu usually, macOS never.
pub fn without_card(options: &mut eframe::NativeOptions) {
    if let WgpuSetup::CreateNew(s) = &mut options.wgpu_options.wgpu_setup {
        // What `WGPU_BACKEND` says may be the reason why the first start failed.
        s.instance_descriptor.backends = wgpu::Backends::PRIMARY | wgpu::Backends::GL;
        s.native_adapter_selector = Some(Arc::new(|all, surface| {
            let fits = |a: &&wgpu::Adapter| a.get_info().device_type == wgpu::DeviceType::Cpu && surface.is_none_or(|s| a.is_surface_supported(s));
            all.iter().find(fits).cloned().ok_or_else(|| "this computer cannot draw without a graphics card".into())
        }));
    }
}

/// Keeps the reason in a file and tells it in a message of the system. A release build on Windows has no other way,
/// nor has an app started from the Finder or a menu.
pub fn failed(why: &str, lang: Option<&str>, software: bool, args: &[String]) {
    let system = sys_locale::get_locale().unwrap_or_default();
    let _ = lang.is_some_and(i18n::set_lang) || i18n::set_lang(&system);
    let mut text = m!("Shaku could not open its window: {}", why).to_string();
    // On macOS the driver comes with the system.
    if !cfg!(target_os = "macos") {
        text += &format!("\n\n{}", m!("Updating the driver of the graphics card often helps."));
    }
    if let Some(p) = keep(why, software) {
        text += &format!("\n\n{}", m!("The reason is also in this file, for a report: {}", p.display()));
    }
    let offer = !software && !cfg!(target_os = "macos");
    if offer {
        text += &format!("\n\n{}", m!("Start without the graphics card? Large drawings are slow then."));
    }
    let buttons = if offer { rfd::MessageButtons::YesNo } else { rfd::MessageButtons::Ok };
    let answer = rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("Shaku").set_description(text).set_buttons(buttons).show();
    // A process can open its windows only once, so another one has to.
    if offer && answer == rfd::MessageDialogResult::Yes
        && let Ok(me) = std::env::current_exe()
    {
        let _ = std::process::Command::new(me).arg(SOFTWARE).args(args).spawn();
    }
}

fn keep(why: &str, software: bool) -> Option<std::path::PathBuf> {
    let p = shaku_host::data_folder()?.join("start-error.txt");
    std::fs::create_dir_all(p.parent()?).ok()?;
    let how = if software { ", without the graphics card" } else { "" };
    let text = format!("Shaku {} on {} {}{how}\n{why}\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    std::fs::write(&p, text).ok()?;
    Some(p)
}
