#![windows_subsystem = "windows"]
//! Cylly's Manager (renameable in Settings): a lightweight, glassy replacement for Windows Task Manager.

mod admin;
mod app;
mod collector;
mod pages;
mod settings;
mod theme;
mod widgets;
mod win;

use eframe::egui;

/// The window/taskbar icon: a violet-to-pink rounded square with a little bar chart.
fn app_icon() -> egui::IconData {
    const S: usize = 64;
    let mut rgba = vec![0u8; S * S * 4];
    let (a, b) = ([167.0, 139.0, 250.0], [232.0, 121.0, 249.0]);
    let radius = 14.0f32;
    let bars = [(16usize, 22usize, 30usize), (28, 34, 14), (40, 46, 24)];
    for y in 0..S {
        for x in 0..S {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // Signed distance to a rounded square.
            let qx = (fx - 32.0).abs() - (32.0 - radius);
            let qy = (fy - 32.0).abs() - (32.0 - radius);
            let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius;
            let cover = (0.5 - d).clamp(0.0, 1.0);
            let t = (fx + fy) / (2.0 * S as f32);
            let mut c = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
            for (x0, x1, top) in bars {
                if x >= x0 && x < x1 && y >= top && y < 50 {
                    c = [255.0, 255.0, 255.0];
                }
            }
            let i = (y * S + x) * 4;
            rgba[i] = c[0] as u8;
            rgba[i + 1] = c[1] as u8;
            rgba[i + 2] = c[2] as u8;
            rgba[i + 3] = (cover * 255.0) as u8;
        }
    }
    egui::IconData { rgba, width: S as u32, height: S as u32 }
}

fn main() -> eframe::Result {
    // When Windows redirects taskmgr.exe here it passes taskmgr's own path (and maybe flags):
    // anything we don't recognise is ignored.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let at_startup = args.iter().any(|a| a == "--startup");
    // Instances started by the admin task / UAC wait for the launcher that started them to exit.
    let handed_off = args.iter().any(|a| a == "--restarted" || a == "--elevated" || a == "--setup-admin");

    let Some(_instance) = win::single_instance(handed_off) else {
        win::focus_existing_instance();
        return Ok(());
    };

    let mut settings = settings::Settings::load();

    // Admin mode: ask once, then always start elevated through a scheduled task (no prompts).
    if std::env::var("CYLLY_NO_SYSTEM").is_err() {
        if win::is_elevated() {
            if !admin::installed() && admin::install(settings.start_with_windows).is_ok() {
                let _ = win::set_run_at_startup(false); // the sign-in task replaces the Run key
            }
            if !settings.admin_asked {
                settings.admin_asked = true;
                settings.save();
            }
        } else if admin::installed() {
            if admin::run_task(at_startup) {
                return Ok(());
            }
        } else if !settings.admin_asked {
            settings.admin_asked = true;
            settings.save();
            let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            let args = if at_startup { "--setup-admin --startup" } else { "--setup-admin" };
            if win::shell_open(&exe, Some(args), "runas").is_ok() {
                return Ok(());
            }
            // Declined: carry on without admin and never ask again (Settings has a button).
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(settings.name())
            .with_app_id("CyllysManager")
            .with_inner_size(settings.window_size)
            .with_min_inner_size([820.0, 520.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(true)
            .with_icon(app_icon()),
        centered: true,
        ..Default::default()
    };
    let title = settings.name();
    eframe::run_native(
        &title,
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, settings, at_startup)))),
    )
}
