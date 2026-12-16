//! Settings: start-up, Task Manager replacement, appearance and behaviour.

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Vec2};

use crate::app::App;
use crate::settings::Accent;
use crate::theme::{self, alpha};
use crate::widgets;
use crate::win;

impl App {
    fn setting_row(&mut self, ui: &mut egui::Ui, title: &str, help: &str, add: impl FnOnce(&mut Self, &mut egui::Ui)) {
        let w = ui.available_width() - 6.0;
        ui.allocate_ui_with_layout(Vec2::new(w, 54.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_height(54.0);
            ui.vertical(|ui| {
                ui.set_width(w - 260.0);
                ui.add_space(6.0);
                ui.label(egui::RichText::new(title).font(theme::semibold(14.0)));
                if !help.is_empty() {
                    ui.label(egui::RichText::new(help).font(theme::font(12.0)).color(theme::TEXT_FAINT));
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(14.0);
                add(self, ui);
            });
        });
    }

    fn settings_card(&mut self, ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut Self, &mut egui::Ui)) {
        let frame = egui::Frame::new()
            .fill(alpha(Color32::WHITE, 0.055))
            .stroke(egui::Stroke::new(1.0, alpha(Color32::WHITE, 0.09)))
            .corner_radius(egui::CornerRadius::same(16))
            .inner_margin(egui::Margin { left: 18, right: 4, top: 12, bottom: 10 });
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(title).font(theme::semibold(16.0)).color(self.palette.accent2));
            ui.add_space(2.0);
            body(self, ui);
        });
        ui.add_space(10.0);
    }

    pub(crate) fn page_settings(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        widgets::section_title(ui, "Settings", "");
        ui.add_space(8.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(ui.available_width() - 8.0);

            self.settings_card(ui, "Start-up & Task Manager", |app, ui| {
                app.setting_row(ui, "Launch when Windows starts", &format!("{} opens when you sign in.", app.settings.name()), |app, ui| {
                    let mut v = app.settings.start_with_windows;
                    if widgets::toggle(ui, &mut v, p.accent).changed() {
                        app.settings.start_with_windows = v;
                        let r = if crate::admin::logon_task_exists() {
                            crate::admin::set_logon_enabled(v)
                        } else {
                            win::set_run_at_startup(v)
                        };
                        app.report(r, if v { "Will launch when Windows starts" } else { "Won't launch at start-up" });
                        app.save_settings();
                    }
                });
                app.setting_row(ui, "Start minimized", "When launched at sign-in, start in the taskbar instead of popping up.", |app, ui| {
                    let mut v = app.settings.start_minimized;
                    if widgets::toggle(ui, &mut v, p.accent).changed() {
                        app.settings.start_minimized = v;
                        app.save_settings();
                    }
                });
                let busy = app.replace_job.is_some();
                let help = if busy {
                    "Waiting for the administrator prompt…".to_string()
                } else if app.replace_actual {
                    format!("On: Ctrl+Shift+Esc, the taskbar menu and taskmgr all open {}.", app.settings.name())
                } else if let Some(other) = win::task_manager_hook() {
                    format!("Another program currently replaces Task Manager: {}", other)
                } else {
                    format!("Open {} everywhere Windows would open Task Manager.", app.settings.name())
                };
                app.setting_row(ui, "Replace Windows Task Manager", &help, |app, ui| {
                    let mut v = app.replace_actual;
                    if busy {
                        ui.spinner();
                    } else if widgets::toggle(ui, &mut v, p.accent).changed() {
                        app.settings.replace_wanted = v;
                        app.save_settings();
                        app.start_replace_job(v);
                    }
                });
            });

            self.settings_card(ui, "Appearance", |app, ui| {
                app.setting_row(ui, "App name", "Rename the app - shown in the title bar and taskbar. Leave blank for the default.", |app, ui| {
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut app.settings.app_name)
                            .desired_width(220.0)
                            .char_limit(40)
                            .hint_text(win::DEFAULT_NAME),
                    );
                    if r.changed() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(app.settings.name()));
                    }
                    if r.lost_focus() {
                        app.save_settings();
                    }
                });
                app.setting_row(ui, "Accent color", "", |app, ui| {
                    for a in Accent::ALL.iter().rev() {
                        let pal = theme::palette(*a);
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                        let sel = app.settings.accent == *a;
                        let painter = ui.painter();
                        painter.circle_filled(r.center(), 13.0, pal.accent);
                        let clip = painter.with_clip_rect(Rect::from_min_max(Pos2::new(r.center().x, r.top()), r.max));
                        clip.circle_filled(r.center(), 13.0, pal.accent2);
                        if sel {
                            painter.circle_stroke(r.center(), 15.0, egui::Stroke::new(2.0, Color32::WHITE));
                        } else if resp.hovered() {
                            painter.circle_stroke(r.center(), 15.0, egui::Stroke::new(1.0, alpha(Color32::WHITE, 0.5)));
                        }
                        if resp.on_hover_text(a.name()).clicked() {
                            app.settings.accent = *a;
                            app.save_settings();
                            theme::apply_style(ui.ctx(), app.palette);
                        }
                    }
                });
                app.setting_row(ui, "Glass tint", "Lower is more see-through, higher is more solid.", |app, ui| {
                    let mut v = app.settings.glass_opacity;
                    if ui.add(egui::Slider::new(&mut v, 0.0..=1.0).show_value(false)).changed() {
                        app.settings.glass_opacity = v;
                    }
                    if ui.input(|i| i.pointer.any_released()) {
                        app.settings.save();
                    }
                });
            });

            self.settings_card(ui, "Behaviour", |app, ui| {
                app.setting_row(ui, "Update speed", "How often numbers and graphs refresh.", |app, ui| {
                    let mut v = app.settings.refresh_ms;
                    if widgets::segmented(ui, &mut v, &[(5000, "Slow"), (2000, "2 s"), (1000, "1 s"), (500, "Fast")], p.accent) {
                        app.settings.refresh_ms = v;
                        app.save_settings();
                    }
                });
                app.setting_row(ui, "Always on top", "Keep this window above other windows.", |app, ui| {
                    let mut v = app.settings.always_on_top;
                    if widgets::toggle(ui, &mut v, p.accent).changed() {
                        app.settings.always_on_top = v;
                        let level = if v { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
                        app.save_settings();
                    }
                });
                app.setting_row(ui, "Ask before ending tasks", "Critical system processes always ask.", |app, ui| {
                    let mut v = app.settings.confirm_end_task;
                    if widgets::toggle(ui, &mut v, p.accent).changed() {
                        app.settings.confirm_end_task = v;
                        app.save_settings();
                    }
                });
                app.setting_row(ui, "Close button minimizes", "Keep running in the taskbar when you close the window.", |app, ui| {
                    let mut v = app.settings.minimize_on_close;
                    if widgets::toggle(ui, &mut v, p.accent).changed() {
                        app.settings.minimize_on_close = v;
                        app.save_settings();
                    }
                });
                app.setting_row(ui, "Group processes by app", "Combine processes with the same name into one expandable row.", |app, ui| {
                    let mut v = app.settings.group_processes;
                    if widgets::toggle(ui, &mut v, p.accent).changed() {
                        app.settings.group_processes = v;
                        app.save_settings();
                    }
                });
            });

            self.settings_card(ui, "About", |app, ui| {
                let me = std::process::id();
                let own = app.snap.procs.iter().find(|pr| pr.pid == me).map(|pr| (pr.mem, pr.cpu));
                let help = match own {
                    Some((m, c)) => format!("Version {} · using {} of memory and {:.1}% CPU right now", env!("CARGO_PKG_VERSION"), widgets::bytes(m), c),
                    None => format!("Version {}", env!("CARGO_PKG_VERSION")),
                };
                let name = app.settings.name();
                app.setting_row(ui, &name, &help, |_, _| {});
                let admin_help = if app.is_admin {
                    "On: always starts with administrator rights, no prompts. You can end system processes, manage services and all startup apps."
                } else {
                    "Off: some processes, services and all-users startup apps can't be changed. Turning it on asks for permission once."
                };
                app.setting_row(ui, "Administrator mode", admin_help, |app, ui| {
                    if !app.is_admin && widgets::pill_button(ui, "Turn on admin mode", p.accent, true, true).clicked() {
                        match win::restart_as_admin() {
                            Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                            Err(e) => app.toast(e, theme::DANGER),
                        }
                    }
                });
                app.setting_row(ui, "Keyboard shortcuts", "Ctrl+F search · Del end task · Ctrl+N run new task · F5 refresh · Esc clear", |_, _| {});
            });
            let _ = Align2::LEFT_TOP;
        });
    }
}
