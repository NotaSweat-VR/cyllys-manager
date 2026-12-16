//! The application shell: glass window chrome, navigation, dialogs, toasts and actions.
//! The individual pages live in `pages/`.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Vec2};

use crate::collector::{self, Cmd, Proc, Shared, Snapshot};
use crate::settings::Settings;
use crate::theme::{self, alpha, Palette};
use crate::widgets;
use crate::win::{self, Priority};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Processes,
    Performance,
    Startup,
    Users,
    Details,
    Services,
    Settings,
}

impl Page {
    pub const ALL: [Page; 7] =
        [Page::Processes, Page::Performance, Page::Startup, Page::Users, Page::Details, Page::Services, Page::Settings];
    fn label(self) -> &'static str {
        match self {
            Page::Processes => "Processes",
            Page::Performance => "Performance",
            Page::Startup => "Startup apps",
            Page::Users => "Users",
            Page::Details => "Details",
            Page::Services => "Services",
            Page::Settings => "Settings",
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Page::Processes => "📋",
            Page::Performance => "📈",
            Page::Startup => "🚀",
            Page::Users => "👥",
            Page::Details => "📄",
            Page::Services => "🔧",
            Page::Settings => "⚙",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PerfSel {
    Cpu,
    Mem,
    Disk(usize),
    Net(usize),
    Gpu(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortCol {
    Name,
    Pid,
    Status,
    Cpu,
    Mem,
    Disk,
    Gpu,
    Threads,
    Handles,
    Priority,
    Session,
    Age,
    WorkingSet,
    Path,
    StartType,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Selection {
    /// pid + creation time, so a reused PID never inherits the selection.
    Pid(u32, i64),
    Group(Arc<str>),
}

/// What a context menu or button acts on: one process or a whole group.
#[derive(Clone)]
pub struct Target {
    pub pids: Vec<u32>,
    pub name: Arc<str>,
    pub desc: Arc<str>,
    pub exe: Option<Arc<str>>,
    pub window: Option<isize>,
    pub suspended: bool,
    pub priority: Option<Priority>,
}

impl Target {
    pub fn single(p: &Proc) -> Self {
        Self {
            pids: vec![p.pid],
            name: p.name.clone(),
            desc: p.desc.clone(),
            exe: p.exe.clone(),
            window: p.window,
            suspended: p.suspended,
            priority: Some(p.priority),
        }
    }
    pub fn group(members: &[&Proc]) -> Self {
        let first = members[0];
        Self {
            pids: members.iter().map(|p| p.pid).collect(),
            name: first.name.clone(),
            desc: first.desc.clone(),
            exe: first.exe.clone(),
            window: members.iter().find_map(|p| p.window),
            suspended: members.iter().all(|p| p.suspended),
            priority: if members.len() == 1 { Some(first.priority) } else { None },
        }
    }
}

pub struct Confirm {
    /// (pid, creation time) of exactly the processes the user picked.
    pub pids: Vec<(u32, i64)>,
    pub label: String,
    pub critical: bool,
}

pub struct Toast {
    text: String,
    color: Color32,
    until: Instant,
}

const CRITICAL: [&str; 11] = [
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "smss.exe",
    "services.exe",
    "lsass.exe",
    "lsaiso.exe",
    "system",
    "registry",
    "memory compression",
    "secure system",
];

pub fn is_critical(name: &str) -> bool {
    let n = name.to_lowercase();
    CRITICAL.contains(&n.as_str())
}

type Job = Arc<Mutex<Option<Result<(), String>>>>;

pub struct App {
    pub(crate) settings: Settings,
    pub(crate) shared: Arc<Shared>,
    pub(crate) tx: Sender<Cmd>,
    pub(crate) snap: Arc<Snapshot>,
    pub(crate) icons: HashMap<Arc<str>, egui::TextureHandle>,
    pub(crate) page: Page,
    pub(crate) perf_sel: PerfSel,
    pub(crate) search: String,
    pub(crate) sort: (SortCol, bool),
    pub(crate) details_sort: (SortCol, bool),
    pub(crate) services_sort: (SortCol, bool),
    pub(crate) selected: Option<Selection>,
    pub(crate) expanded: HashSet<Arc<str>>,
    pub(crate) collapsed: HashSet<&'static str>,
    pub(crate) confirm: Option<Confirm>,
    pub(crate) run_dialog: Option<(String, bool)>,
    pub(crate) toasts: Vec<Toast>,
    pub(crate) palette: Palette,
    pub(crate) is_admin: bool,
    pub(crate) replace_actual: bool,
    pub(crate) replace_job: Option<(bool, Job)>,
    pub(crate) scroll_to_selected: bool,
    /// Last on-screen order, reused while the list is "frozen" (something selected or the
    /// mouse is over the list) so rows never move under the cursor.
    pub(crate) rank_groups: HashMap<String, usize>,
    pub(crate) rank_procs: HashMap<u32, usize>,
    pub(crate) rank_sort: Option<(SortCol, bool, bool)>,
    pub(crate) rank_details: HashMap<u32, usize>,
    pub(crate) rank_details_sort: Option<(SortCol, bool)>,
    hwnd: Option<isize>,
    last_shape: (i32, i32, bool),
    last_visible: bool,
    start_minimized: bool,
    frames: u64,
    services_wanted: bool,
    startup_requested: bool,
    focus_search: bool,
    last_interval: u64,
    trim_at: Option<Instant>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, mut settings: Settings, launched_at_startup: bool) -> Self {
        let ctx = cc.egui_ctx.clone();
        theme::install_fonts(&ctx);
        let palette = theme::palette(settings.accent);
        theme::apply_style(&ctx, palette);

        let no_system = std::env::var("CYLLY_NO_SYSTEM").is_ok();
        if !no_system {
            // Launch at sign-in is on by default; re-registering also keeps the path current if the exe moved.
            if crate::admin::logon_task_exists() {
                // Admin mode starts us from the sign-in task instead.
                let _ = win::set_run_at_startup(false);
            } else if settings.start_with_windows {
                let _ = win::set_run_at_startup(true);
            } else if !settings.first_run_done || win::runs_at_startup() {
                let _ = win::set_run_at_startup(false);
            }
            settings.first_run_done = true;
            settings.save();
        }
        let replace_actual = win::task_manager_replaced_by_us();
        settings.replace_task_manager = replace_actual;

        // Test hook: CYLLY_TEST_PAGE=performance|startup|users|details|services|settings
        let page = match std::env::var("CYLLY_TEST_PAGE").unwrap_or_default().as_str() {
            "performance" => Page::Performance,
            "startup" => Page::Startup,
            "users" => Page::Users,
            "details" => Page::Details,
            "services" => Page::Services,
            "settings" => Page::Settings,
            _ => Page::Processes,
        };
        let (shared, tx) = collector::spawn(ctx.clone(), settings.refresh_ms);
        let last_interval = settings.refresh_ms;
        let mut app = Self {
            start_minimized: launched_at_startup && settings.start_minimized,
            settings,
            shared,
            tx,
            snap: Arc::new(Snapshot::default()),
            icons: HashMap::new(),
            page,
            perf_sel: PerfSel::Cpu,
            search: String::new(),
            sort: (SortCol::Cpu, true),
            details_sort: (SortCol::Name, false),
            services_sort: (SortCol::Name, false),
            selected: None,
            expanded: HashSet::new(),
            collapsed: HashSet::new(),
            confirm: None,
            run_dialog: None,
            toasts: Vec::new(),
            palette,
            is_admin: win::is_elevated(),
            replace_actual,
            replace_job: None,
            scroll_to_selected: false,
            rank_groups: HashMap::new(),
            rank_procs: HashMap::new(),
            rank_sort: None,
            rank_details: HashMap::new(),
            rank_details_sort: None,
            hwnd: None,
            last_shape: (0, 0, false),
            last_visible: true,
            frames: 0,
            services_wanted: false,
            startup_requested: false,
            focus_search: false,
            last_interval,
            trim_at: Some(Instant::now() + Duration::from_secs(3)),
        };
        // Take over Task Manager right away (one administrator prompt), unless the user said no.
        if !no_system && app.settings.replace_wanted && !app.replace_actual {
            app.start_replace_job(true);
        }
        app
    }

    pub(crate) fn save_settings(&mut self) {
        self.settings.save();
        let p = theme::palette(self.settings.accent);
        self.palette = p;
    }

    pub(crate) fn toast(&mut self, text: impl Into<String>, color: Color32) {
        self.toasts.push(Toast { text: text.into(), color, until: Instant::now() + Duration::from_millis(3500) });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    pub(crate) fn report(&mut self, r: Result<(), String>, ok: &str) {
        match r {
            Ok(()) => self.toast(ok, theme::GOOD),
            Err(e) => self.toast(e, theme::DANGER),
        }
    }

    pub(crate) fn refresh_now(&self) {
        let _ = self.tx.send(Cmd::RefreshNow);
    }

    pub(crate) fn icon(&self, exe: &Option<Arc<str>>) -> Option<&egui::TextureHandle> {
        exe.as_ref().and_then(|e| self.icons.get(e))
    }

    // ───────────── actions ─────────────

    pub(crate) fn request_end(&mut self, pids: Vec<u32>, label: String, names: &[Arc<str>]) {
        let critical = names.iter().any(|n| is_critical(n));
        // Remember which process instance each PID is right now.
        let pids: Vec<(u32, i64)> = pids
            .iter()
            .filter_map(|pid| self.snap.procs.iter().find(|p| p.pid == *pid).map(|p| (p.pid, p.created)))
            .collect();
        if self.settings.confirm_end_task || critical {
            self.confirm = Some(Confirm { pids, label, critical });
        } else {
            self.end_now(&pids, &label);
        }
    }

    pub(crate) fn end_now(&mut self, pids: &[(u32, i64)], label: &str) {
        // Re-check against the live process list right before ending anything: a PID whose
        // process already exited (and may have been reused by another program) is skipped.
        let live: std::collections::HashMap<u32, i64> =
            win::query_processes(&mut Vec::new()).into_iter().map(|p| (p.pid, p.create_time)).collect();
        let mut err = None;
        let mut gone = 0;
        for &(pid, created) in pids {
            if live.get(&pid) != Some(&created) {
                gone += 1;
                continue;
            }
            if let Err(e) = win::end_process(pid) {
                err = Some(e);
            }
        }
        match err {
            None if gone == pids.len() => self.toast(format!("{} had already closed", label), theme::WARN),
            None => self.toast(format!("Ended {}", label), theme::GOOD),
            Some(e) => self.toast(format!("{}: {}", label, e), theme::DANGER),
        }
        self.selected = None;
        self.refresh_now();
    }

    /// The process and every descendant (children started after their parent).
    pub(crate) fn tree_of(&self, pid: u32) -> Vec<u32> {
        let procs = &self.snap.procs;
        let mut out = vec![pid];
        let mut i = 0;
        while i < out.len() {
            let parent = out[i];
            let parent_age = procs.iter().find(|p| p.pid == parent).map(|p| p.age_secs).unwrap_or(u64::MAX);
            for c in procs.iter().filter(|p| p.ppid == parent && p.pid != parent && p.age_secs <= parent_age) {
                if !out.contains(&c.pid) {
                    out.push(c.pid);
                }
            }
            i += 1;
        }
        out
    }

    pub(crate) fn restart_explorer(&mut self) {
        let pids: Vec<u32> =
            self.snap.procs.iter().filter(|p| p.name.eq_ignore_ascii_case("explorer.exe")).map(|p| p.pid).collect();
        std::thread::spawn(move || {
            for pid in pids {
                let _ = win::end_process(pid);
            }
            std::thread::sleep(Duration::from_millis(1500));
            let running = win::query_processes(&mut Vec::new()).iter().any(|p| p.name.eq_ignore_ascii_case("explorer.exe"));
            if !running {
                let _ = win::shell_open("explorer.exe", None, "open");
            }
        });
        self.toast("Restarting Windows Explorer…", theme::GOOD);
    }

    /// Shared right-click menu for processes and groups.
    pub(crate) fn process_menu(&mut self, ui: &mut egui::Ui, t: &Target) {
        ui.set_min_width(210.0);
        let single = t.pids.len() == 1;
        if let Some(h) = t.window {
            if ui.button("↗  Switch to").clicked() {
                win::switch_to_window(h);
                ui.close();
            }
        }
        let end_label = if single { "✖  End task".to_string() } else { format!("✖  End task ({} processes)", t.pids.len()) };
        if ui.button(end_label).clicked() {
            self.request_end(t.pids.clone(), t.desc.to_string(), std::slice::from_ref(&t.name));
            ui.close();
        }
        if single && ui.button("🌲  End process tree").clicked() {
            let pids = self.tree_of(t.pids[0]);
            let label = format!("{} and {} child process(es)", t.desc, pids.len() - 1);
            self.request_end(pids, label, std::slice::from_ref(&t.name));
            ui.close();
        }
        let (verb, suspend) = if t.suspended { ("▶  Resume", false) } else { ("⏸  Suspend", true) };
        if ui.button(verb).clicked() {
            let mut res = Ok(());
            for &pid in &t.pids {
                if let Err(e) = win::set_suspended(pid, suspend) {
                    res = Err(e);
                }
            }
            self.report(res, if suspend { "Suspended" } else { "Resumed" });
            self.refresh_now();
            ui.close();
        }
        if let (true, Some(cur)) = (single, t.priority) {
            ui.menu_button("⚡  Set priority", |ui| {
                for p in Priority::ALL {
                    let label = if p == cur { format!("● {}", p.label()) } else { format!("   {}", p.label()) };
                    if ui.button(label).clicked() {
                        let r = win::set_priority(t.pids[0], p);
                        self.report(r, &format!("Priority set to {}", p.label()));
                        self.refresh_now();
                        ui.close();
                    }
                }
            });
        }
        let pinned = self.settings.pinned.iter().any(|n| n.eq_ignore_ascii_case(&t.name));
        if ui.button(if pinned { "📌  Unpin" } else { "📌  Pin to top" }).clicked() {
            if pinned {
                self.settings.pinned.retain(|n| !n.eq_ignore_ascii_case(&t.name));
            } else {
                self.settings.pinned.push(t.name.to_string());
            }
            self.save_settings();
            ui.close();
        }
        if t.name.eq_ignore_ascii_case("explorer.exe") && ui.button("🔄  Restart Explorer").clicked() {
            self.restart_explorer();
            ui.close();
        }
        ui.separator();
        if let Some(exe) = &t.exe {
            if ui.button("📂  Open file location").clicked() {
                win::open_file_location(exe);
                ui.close();
            }
            if ui.button("ℹ  Properties").clicked() {
                win::open_properties(exe);
                ui.close();
            }
        }
        if ui.button("🔎  Search online").clicked() {
            win::search_online(&format!("{} {}", t.name, t.desc));
            ui.close();
        }
        ui.menu_button("📋  Copy", |ui| {
            if ui.button("Name").clicked() {
                ui.ctx().copy_text(t.name.to_string());
                ui.close();
            }
            if ui.button("PID").clicked() {
                ui.ctx().copy_text(t.pids.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(", "));
                ui.close();
            }
            if let Some(exe) = &t.exe {
                if ui.button("Path").clicked() {
                    ui.ctx().copy_text(exe.to_string());
                    ui.close();
                }
            }
        });
        if single && self.page != Page::Details && ui.button("📄  Go to details").clicked() {
            self.page = Page::Details;
            self.selected = self.pid_selection(t.pids[0]);
            self.scroll_to_selected = true;
            ui.close();
        }
    }

    // ───────────── window chrome ─────────────

    fn window_housekeeping(&mut self, ctx: &egui::Context) {
        let (inner, maximized, minimized, ppp) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.maximized.unwrap_or(false), v.minimized.unwrap_or(false), i.pixels_per_point())
        });
        if self.hwnd.is_none() && self.frames >= 1 {
            self.hwnd = win::own_window(&self.settings.name());
            if let Some(h) = self.hwnd {
                win::enable_blur(h, true);
                if self.settings.always_on_top {
                    ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
                }
            }
            if self.start_minimized {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                self.start_minimized = false;
            }
        }
        if let (Some(h), Some(r)) = (self.hwnd, inner) {
            let shape = ((r.width() * ppp).round() as i32, (r.height() * ppp).round() as i32, maximized);
            if shape != self.last_shape && shape.0 > 0 {
                win::round_corners(h, shape.0, shape.1, (28.0 * ppp / 1.25).round() as i32, maximized);
                self.last_shape = shape;
                if !maximized {
                    self.settings.window_size = [r.width(), r.height()];
                }
            }
        }
        let visible = !minimized;
        if visible != self.last_visible {
            self.last_visible = visible;
            let _ = self.tx.send(Cmd::Visible(visible));
            if !visible {
                self.trim_at = Some(Instant::now() + Duration::from_millis(300));
            }
        }
        if self.trim_at.is_some_and(|t| Instant::now() >= t) {
            win::trim_memory();
            self.trim_at = Some(Instant::now() + Duration::from_secs(300));
        }
        let want_services = self.page == Page::Services || self.page == Page::Details;
        if want_services != self.services_wanted {
            self.services_wanted = want_services;
            let _ = self.tx.send(Cmd::WantServices(want_services));
        }
        if self.page == Page::Startup && !self.startup_requested {
            self.startup_requested = true;
            let _ = self.tx.send(Cmd::RefreshStartup);
        }
        if self.settings.refresh_ms != self.last_interval {
            self.last_interval = self.settings.refresh_ms;
            let _ = self.tx.send(Cmd::Interval(self.settings.refresh_ms));
        }
    }

    fn pull_data(&mut self, ctx: &egui::Context) {
        let latest = self.shared.snap.lock().unwrap().clone();
        if latest.seq != self.snap.seq {
            self.snap = latest;
            if self.selected.is_some() && self.selected_target().is_none() {
                self.selected = None;
            }
        }
        let new_icons: Vec<_> = std::mem::take(&mut *self.shared.icons.lock().unwrap());
        for (path, img) in new_icons {
            if let Some(img) = img {
                let ci = egui::ColorImage::from_rgba_unmultiplied(img.size, &img.rgba);
                let tex = ctx.load_texture(format!("icon:{}", path), ci, egui::TextureOptions::LINEAR);
                self.icons.insert(path, tex);
            }
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.memory(|m| m.focused().is_some());
        let (ctrl_f, del, esc, f5, ctrl_n) = ctx.input(|i| {
            (
                i.modifiers.command && i.key_pressed(egui::Key::F),
                i.key_pressed(egui::Key::Delete),
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::F5),
                i.modifiers.command && i.key_pressed(egui::Key::N),
            )
        });
        if ctrl_f {
            self.focus_search = true;
        }
        if ctrl_n {
            self.run_dialog = Some((String::new(), false));
        }
        if f5 {
            self.refresh_now();
            if self.page == Page::Startup {
                let _ = self.tx.send(Cmd::RefreshStartup);
            }
        }
        if esc && self.confirm.is_none() && self.run_dialog.is_none() {
            if !self.search.is_empty() {
                self.search.clear();
            } else {
                self.selected = None;
            }
        }
        if del && !typing && self.confirm.is_none() {
            if let Some(t) = self.selected_target() {
                self.request_end(t.pids.clone(), t.desc.to_string(), std::slice::from_ref(&t.name));
            }
        }
    }

    /// True while the user is choosing a row: rows keep their places instead of re-sorting.
    pub(crate) fn list_frozen(&self, ui: &egui::Ui) -> bool {
        self.selected.is_some() || ui.rect_contains_pointer(ui.available_rect_before_wrap())
    }

    pub(crate) fn pid_selection(&self, pid: u32) -> Option<Selection> {
        self.snap.procs.iter().find(|p| p.pid == pid).map(|p| Selection::Pid(p.pid, p.created))
    }

    pub(crate) fn selected_target(&self) -> Option<Target> {
        match self.selected.as_ref()? {
            Selection::Pid(pid, created) => {
                self.snap.procs.iter().find(|p| p.pid == *pid && p.created == *created).map(Target::single)
            }
            Selection::Group(name) => {
                let members: Vec<&Proc> = self.snap.procs.iter().filter(|p| p.name.eq_ignore_ascii_case(name)).collect();
                if members.is_empty() { None } else { Some(Target::group(&members)) }
            }
        }
    }

    fn resize_edges(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        if maximized {
            return;
        }
        let Some(pos) = ui.ctx().input(|i| i.pointer.hover_pos()) else { return };
        let m = 6.0;
        let (l, r, t, b) =
            (pos.x - rect.left() < m, rect.right() - pos.x < m, pos.y - rect.top() < m, rect.bottom() - pos.y < m);
        use egui::ResizeDirection as D;
        let dir = match (l, r, t, b) {
            (true, _, true, _) => Some((D::NorthWest, egui::CursorIcon::ResizeNwSe)),
            (_, true, true, _) => Some((D::NorthEast, egui::CursorIcon::ResizeNeSw)),
            (true, _, _, true) => Some((D::SouthWest, egui::CursorIcon::ResizeNeSw)),
            (_, true, _, true) => Some((D::SouthEast, egui::CursorIcon::ResizeNwSe)),
            (true, ..) => Some((D::West, egui::CursorIcon::ResizeHorizontal)),
            (_, true, ..) => Some((D::East, egui::CursorIcon::ResizeHorizontal)),
            (_, _, true, _) => Some((D::North, egui::CursorIcon::ResizeVertical)),
            (_, _, _, true) => Some((D::South, egui::CursorIcon::ResizeVertical)),
            _ => None,
        };
        if let Some((d, cursor)) = dir {
            ui.ctx().set_cursor_icon(cursor);
            if ui.ctx().input(|i| i.pointer.primary_pressed()) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::BeginResize(d));
            }
        }
    }

    fn title_bar(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let p = self.palette;
        let ctx = ui.ctx().clone();
        let drag = ui.interact(rect, ui.scope_id().with("titlebar"), Sense::click_and_drag());
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if drag.double_clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        } else if drag.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        let painter = ui.painter();
        // Logo: gradient bubble with a tiny bar chart.
        let logo = Rect::from_center_size(Pos2::new(rect.left() + 28.0, rect.center().y), Vec2::splat(26.0));
        painter.rect_filled(logo, CornerRadius::same(8), p.accent);
        let clip = painter.with_clip_rect(logo);
        theme::glow(&clip, logo.right_bottom() - Vec2::splat(4.0), 22.0, alpha(p.accent2, 1.0));
        for (i, h) in [8.0, 14.0, 10.0].iter().enumerate() {
            let x = logo.left() + 7.0 + i as f32 * 5.0;
            let bar = Rect::from_min_max(Pos2::new(x, logo.bottom() - 6.0 - h), Pos2::new(x + 3.0, logo.bottom() - 6.0));
            painter.rect_filled(bar, CornerRadius::same(1), Color32::WHITE);
        }
        let name = self.settings.name();
        painter.text(Pos2::new(logo.right() + 10.0, rect.center().y), Align2::LEFT_CENTER, &name, theme::semibold(15.0), theme::TEXT);
        if self.is_admin {
            let galley_w = painter.layout_no_wrap(name.clone(), theme::semibold(15.0), Color32::WHITE).size().x;
            let b = Rect::from_min_size(Pos2::new(logo.right() + 18.0 + galley_w, rect.center().y - 9.0), Vec2::new(52.0, 18.0));
            painter.rect_filled(b, CornerRadius::same(9), alpha(theme::WARN, 0.25));
            painter.text(b.center(), Align2::CENTER_CENTER, "ADMIN", theme::semibold(10.5), theme::WARN);
        }

        // Search in the middle.
        let sw = (rect.width() * 0.34).clamp(220.0, 420.0);
        let search_rect = Rect::from_center_size(rect.center(), Vec2::new(sw, 32.0));
        let id = egui::Id::new("global-search");
        ui.scope_builder(egui::UiBuilder::new().max_rect(search_rect), |ui| {
            let r = widgets::search_box(ui, &mut self.search, sw, id);
            if self.focus_search {
                r.request_focus();
                self.focus_search = false;
            }
        });

        // Window buttons.
        let bw = 46.0;
        let mut x = rect.right() - bw;
        let buttons: [(&str, u8); 3] = [("close", 0), ("max", 1), ("min", 2)];
        for (name, kind) in buttons {
            let r = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(bw, rect.height()));
            let resp = ui.interact(r, ui.scope_id().with(name), Sense::click());
            let hovered = resp.hovered();
            let painter = ui.painter();
            if hovered {
                let fill = if kind == 0 { Color32::from_rgb(232, 17, 35) } else { alpha(Color32::WHITE, 0.10) };
                let cr = if kind == 0 && !maximized { CornerRadius { ne: 14, ..CornerRadius::ZERO } } else { CornerRadius::ZERO };
                painter.rect_filled(r, cr, fill);
            }
            let c = r.center();
            let s = Stroke::new(1.1, if hovered && kind == 0 { Color32::WHITE } else { theme::TEXT });
            match kind {
                0 => {
                    painter.line_segment([c + Vec2::new(-5.0, -5.0), c + Vec2::new(5.0, 5.0)], s);
                    painter.line_segment([c + Vec2::new(5.0, -5.0), c + Vec2::new(-5.0, 5.0)], s);
                }
                1 => {
                    if maximized {
                        painter.rect_stroke(Rect::from_center_size(c + Vec2::new(-1.5, 1.5), Vec2::splat(8.0)), CornerRadius::same(2), s, egui::StrokeKind::Middle);
                        painter.line_segment([c + Vec2::new(-2.5, -5.5), c + Vec2::new(5.5, -5.5)], s);
                        painter.line_segment([c + Vec2::new(5.5, -5.5), c + Vec2::new(5.5, 2.5)], s);
                    } else {
                        painter.rect_stroke(Rect::from_center_size(c, Vec2::splat(10.0)), CornerRadius::same(2), s, egui::StrokeKind::Middle);
                    }
                }
                _ => {
                    painter.line_segment([c + Vec2::new(-5.0, 0.0), c + Vec2::new(5.0, 0.0)], s);
                }
            }
            if resp.clicked() {
                match kind {
                    0 => {
                        if self.settings.minimize_on_close {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        } else {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                    1 => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized)),
                    _ => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                }
            }
            x -= bw;
        }

        // Always-on-top pin.
        let pin = Rect::from_min_size(Pos2::new(x + 4.0, rect.top() + 7.0), Vec2::new(36.0, rect.height() - 14.0));
        let resp = ui.interact(pin, ui.scope_id().with("pin"), Sense::click()).on_hover_text("Keep on top of other windows");
        let on = self.settings.always_on_top;
        if on || resp.hovered() {
            ui.painter().rect_filled(pin, CornerRadius::same(9), alpha(p.accent, if on { 0.45 } else { 0.18 }));
        }
        ui.painter().text(pin.center(), Align2::CENTER_CENTER, "📌", theme::font(14.0), if on { Color32::WHITE } else { theme::TEXT_DIM });
        if resp.clicked() {
            self.settings.always_on_top = !on;
            let level = if !on { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
            self.save_settings();
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let p = self.palette;
        let mut y = rect.top() + 6.0;
        for page in Page::ALL {
            if page == Page::Settings {
                continue;
            }
            let r = Rect::from_min_size(Pos2::new(rect.left() + 10.0, y), Vec2::new(rect.width() - 20.0, 38.0));
            self.nav_item(ui, r, page, p);
            y += 42.0;
        }

        // Live mini meters.
        let snap = self.snap.clone();
        let meters_top = rect.bottom() - 46.0 - 4.0 * 34.0 - 10.0;
        if meters_top > y + 10.0 {
            let card = Rect::from_min_max(Pos2::new(rect.left() + 10.0, meters_top), Pos2::new(rect.right() - 10.0, rect.bottom() - 56.0));
            theme::card(ui.painter(), card, None);
            let mem_pct = if snap.mem_total > 0 { snap.mem_used as f32 / snap.mem_total as f32 * 100.0 } else { 0.0 };
            let disk = snap.disks.iter().map(|d| d.active).fold(0.0, f32::max);
            let gpu = snap.gpus.iter().map(|g| g.util).fold(0.0, f32::max);
            let rows = [("CPU", snap.cpu, theme::CPU), ("Memory", mem_pct, theme::MEM), ("Disk", disk, theme::DISK), ("GPU", gpu, theme::GPU)];
            let mut my = card.top() + 10.0;
            for (label, v, c) in rows {
                let painter = ui.painter();
                painter.text(Pos2::new(card.left() + 12.0, my + 6.0), Align2::LEFT_CENTER, label, theme::font(12.0), theme::TEXT_DIM);
                painter.text(Pos2::new(card.right() - 12.0, my + 6.0), Align2::RIGHT_CENTER, format!("{:.0}%", v), theme::semibold(12.0), c);
                widgets::bar(painter, Rect::from_min_size(Pos2::new(card.left() + 12.0, my + 16.0), Vec2::new(card.width() - 24.0, 5.0)), v / 100.0, c);
                my += 34.0;
            }
        }

        let r = Rect::from_min_size(Pos2::new(rect.left() + 10.0, rect.bottom() - 46.0), Vec2::new(rect.width() - 20.0, 38.0));
        self.nav_item(ui, r, Page::Settings, p);
    }

    fn nav_item(&mut self, ui: &mut egui::Ui, r: Rect, page: Page, p: Palette) {
        let resp = ui.interact(r, ui.scope_id().with(("nav", page.label())), Sense::click());
        let selected = self.page == page;
        let t = ui.ctx().animate_bool_with_time(resp.id, selected, 0.12);
        let painter = ui.painter();
        if t > 0.0 {
            painter.rect_filled(r, CornerRadius::same(12), alpha(p.accent, 0.28 * t));
            let ind = Rect::from_min_size(Pos2::new(r.left(), r.center().y - 9.0 * t), Vec2::new(3.0, 18.0 * t));
            painter.rect_filled(ind, CornerRadius::same(2), p.accent2);
        } else if resp.hovered() {
            painter.rect_filled(r, CornerRadius::same(12), alpha(Color32::WHITE, 0.06));
        }
        painter.text(Pos2::new(r.left() + 16.0, r.center().y), Align2::LEFT_CENTER, page.icon(), theme::font(15.0), if selected { p.accent2 } else { theme::TEXT_DIM });
        painter.text(
            Pos2::new(r.left() + 44.0, r.center().y),
            Align2::LEFT_CENTER,
            page.label(),
            if selected { theme::semibold(14.0) } else { theme::font(14.0) },
            if selected { Color32::WHITE } else { theme::TEXT_DIM },
        );
        if resp.clicked() {
            self.page = page;
            if page == Page::Startup {
                let _ = self.tx.send(Cmd::RefreshStartup);
            }
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        if let Some(c) = &self.confirm {
            let (pids, label, critical) = (c.pids.clone(), c.label.clone(), c.critical);
            let mut close = false;
            let mut go = false;
            let modal = egui::Modal::new(egui::Id::new("confirm-end")).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(egui::RichText::new(if critical { "⚠  End a critical system process?" } else { "End task?" }).font(theme::semibold(18.0)));
                ui.add_space(6.0);
                if critical {
                    ui.label(egui::RichText::new(format!("Ending {} will make Windows crash or restart immediately. Unsaved work will be lost.", label)).color(theme::WARN));
                } else {
                    ui.label(format!("End {}? Unsaved data in it will be lost.", label));
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if widgets::pill_button(ui, if critical { "End anyway" } else { "End task" }, theme::DANGER, true, true).clicked() {
                        go = true;
                    }
                    if widgets::pill_button(ui, "Cancel", p.accent, false, true).clicked() {
                        close = true;
                    }
                });
            });
            if go {
                self.confirm = None;
                self.end_now(&pids, &label);
            } else if close || modal.should_close() {
                self.confirm = None;
            }
        }

        if let Some((mut text, mut admin)) = self.run_dialog.take() {
            let mut keep = true;
            let mut run = false;
            let modal = egui::Modal::new(egui::Id::new("run-task")).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(egui::RichText::new("Run new task").font(theme::semibold(18.0)));
                ui.label(egui::RichText::new("Type the name of a program, folder, document or website.").color(theme::TEXT_DIM));
                ui.add_space(6.0);
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY).hint_text("e.g. notepad, cmd, %temp%, https://…"));
                if !r.has_focus() && ui.memory(|m| m.focused().is_none()) {
                    r.request_focus();
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    run = true;
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    widgets::toggle(ui, &mut admin, p.accent);
                    ui.label("Create this task with administrator rights");
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if widgets::pill_button(ui, "Run", p.accent, true, true).clicked() {
                        run = true;
                    }
                    if widgets::pill_button(ui, "Cancel", p.accent, false, true).clicked() {
                        keep = false;
                    }
                });
            });
            if run {
                let r = win::run_task(&text, admin);
                let ok = r.is_ok();
                self.report(r, &format!("Started {}", text.trim()));
                if ok {
                    keep = false;
                }
            }
            if modal.should_close() {
                keep = false;
            }
            if keep {
                self.run_dialog = Some((text, admin));
            }
        }
    }

    fn paint_toasts(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let now = Instant::now();
        self.toasts.retain(|t| t.until > now);
        let mut y = rect.bottom() - 16.0;
        for t in self.toasts.iter().rev() {
            let galley = ui.painter().layout(t.text.clone(), theme::font(13.0), theme::TEXT, 360.0);
            let size = galley.size() + Vec2::new(34.0, 18.0);
            let r = Rect::from_min_size(Pos2::new(rect.right() - 16.0 - size.x, y - size.y), size);
            let painter = ui.painter();
            painter.rect_filled(r.translate(Vec2::new(0.0, 4.0)), CornerRadius::same(12), alpha(Color32::BLACK, 0.35));
            painter.rect_filled(r, CornerRadius::same(12), theme::mix(self.palette.base, Color32::from_rgb(30, 22, 50), 0.6));
            painter.rect_stroke(r, CornerRadius::same(12), Stroke::new(1.0, alpha(t.color, 0.7)), egui::StrokeKind::Inside);
            painter.circle_filled(Pos2::new(r.left() + 14.0, r.center().y), 4.0, t.color);
            painter.galley(Pos2::new(r.left() + 24.0, r.top() + 9.0), galley, theme::TEXT);
            y -= size.y + 8.0;
        }
        if let Some(next) = self.toasts.iter().map(|t| t.until).min() {
            ui.ctx().request_repaint_after(next.saturating_duration_since(now) + Duration::from_millis(20));
        }
    }

    fn poll_jobs(&mut self, ctx: &egui::Context) {
        if let Some((want, job)) = &self.replace_job {
            let done = job.lock().unwrap().take();
            match done {
                Some(r) => {
                    let want = *want;
                    self.replace_job = None;
                    self.replace_actual = win::task_manager_replaced_by_us();
                    self.settings.replace_task_manager = self.replace_actual;
                    self.save_settings();
                    if want && r.is_err() && !self.replace_actual {
                        // Declined or failed: don't ask again on every launch.
                        self.settings.replace_wanted = false;
                        self.save_settings();
                        let why = r.err().unwrap_or_default();
                        self.toast(
                            format!("Task Manager wasn't replaced ({}). You can turn it on in Settings.", why),
                            theme::WARN,
                        );
                    } else {
                        let msg = if want {
                            format!("{} now opens instead of Task Manager (Ctrl+Shift+Esc too)", self.settings.name())
                        } else {
                            "Windows Task Manager restored".to_string()
                        };
                        self.report(r, &msg);
                    }
                }
                None => ctx.request_repaint_after(Duration::from_millis(200)),
            }
        }
    }

    pub(crate) fn start_replace_job(&mut self, on: bool) {
        if self.replace_job.is_some() {
            return;
        }
        let job: Job = Arc::new(Mutex::new(None));
        let j = job.clone();
        std::thread::spawn(move || {
            let r = win::set_replace_task_manager(on);
            *j.lock().unwrap() = Some(r);
        });
        self.replace_job = Some((on, job));
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.pull_data(ctx);
        self.window_housekeeping(ctx);
        self.shortcuts(ctx);
        self.poll_jobs(ctx);
        self.frames += 1;
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let full = ui.max_rect();
        let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        theme::paint_window_glass(ui.painter(), full, self.palette, self.settings.glass_opacity, !maximized);

        let title = Rect::from_min_size(full.min, Vec2::new(full.width(), 50.0));
        self.title_bar(ui, title);

        let side = Rect::from_min_max(Pos2::new(full.left(), title.bottom()), Pos2::new(full.left() + 200.0, full.bottom()));
        self.sidebar(ui, side);

        let content = Rect::from_min_max(Pos2::new(side.right() + 4.0, title.bottom() + 4.0), Pos2::new(full.right() - 16.0, full.bottom() - 14.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(content).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
            ui.set_clip_rect(content.expand(2.0));
            match self.page {
                Page::Processes => self.page_processes(ui),
                Page::Performance => self.page_performance(ui),
                Page::Startup => self.page_startup(ui),
                Page::Users => self.page_users(ui),
                Page::Details => self.page_details(ui),
                Page::Services => self.page_services(ui),
                Page::Settings => self.page_settings(ui),
            }
        });

        self.resize_edges(ui, full);
        self.paint_toasts(ui, full);
        let ctx = ui.ctx().clone();
        self.dialogs(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.settings.save();
    }
}
