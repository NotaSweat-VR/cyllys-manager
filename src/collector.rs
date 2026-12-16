//! Background sampler. Builds an immutable `Snapshot` every refresh tick and hands it to the
//! UI through an `Arc` swap, so the UI thread never waits on system calls.
//! While the window is minimized it drops to a light 5 s tick (CPU/memory/network only).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::win::{self, PerfInfo, Priority, Service, Session, StartupItem};

pub const HISTORY: usize = 60;

#[derive(Clone, Default)]
pub struct Ring(pub VecDeque<f32>);

impl Ring {
    pub fn push(&mut self, v: f32) {
        if self.0.len() >= HISTORY {
            self.0.pop_front();
        }
        self.0.push_back(v);
    }
    pub fn last(&self) -> f32 {
        self.0.back().copied().unwrap_or(0.0)
    }
    pub fn max(&self) -> f32 {
        self.0.iter().copied().fold(0.0, f32::max)
    }
}

#[derive(Clone)]
pub struct Proc {
    pub pid: u32,
    /// Kernel creation time; (pid, created) identifies one exact process instance.
    pub created: i64,
    pub ppid: u32,
    pub name: Arc<str>,
    /// Friendly name from the exe's version info, or the name without ".exe".
    pub desc: Arc<str>,
    pub exe: Option<Arc<str>>,
    pub cpu: f32,
    pub mem: u64,
    pub working_set: u64,
    pub commit: u64,
    pub disk_bps: f64,
    pub gpu: f32,
    pub threads: u32,
    pub handles: u32,
    pub session: u32,
    pub priority: Priority,
    pub suspended: bool,
    pub window: Option<isize>,
    /// Seconds since the process started.
    pub age_secs: u64,
}

#[derive(Clone, Default)]
pub struct DiskStat {
    pub name: String,
    pub active: f32,
    pub read_bps: f64,
    pub write_bps: f64,
    pub hist: Ring,
}

#[derive(Clone, Default)]
pub struct NetStat {
    pub name: String,
    pub rx_bps: f64,
    pub tx_bps: f64,
    pub hist: Ring,
    pub link_bps: Option<u64>,
}

#[derive(Clone, Default)]
pub struct GpuStat {
    pub name: String,
    pub util: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub hist: Ring,
}

#[derive(Clone, Default)]
pub struct Volume {
    pub mount: String,
    pub label: String,
    pub fs: String,
    pub total: u64,
    pub avail: u64,
    pub removable: bool,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub seq: u64,
    pub procs: Vec<Proc>,
    pub cpu: f32,
    pub cores: Vec<f32>,
    pub cpu_freq_mhz: u64,
    pub cpu_name: String,
    pub logical_cores: usize,
    pub physical_cores: usize,
    pub mem_total: u64,
    pub mem_used: u64,
    pub mem_avail: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub perf: PerfInfo,
    pub uptime: u64,
    pub disks: Vec<DiskStat>,
    pub nets: Vec<NetStat>,
    pub gpus: Vec<GpuStat>,
    pub volumes: Vec<Volume>,
    pub hist_cpu: Ring,
    pub hist_mem: Ring,
    pub hist_cores: Vec<Ring>,
    pub services: Arc<Vec<Service>>,
    pub sessions: Vec<Session>,
    pub startup: Arc<Vec<StartupItem>>,
    pub startup_loaded: bool,
    pub services_loaded: bool,
}

pub struct IconImg {
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

pub enum Cmd {
    Interval(u64),
    Visible(bool),
    WantServices(bool),
    RefreshStartup,
    RefreshNow,
}

pub struct Shared {
    pub snap: Mutex<Arc<Snapshot>>,
    pub icons: Mutex<Vec<(Arc<str>, Option<IconImg>)>>,
}

pub fn spawn(ctx: eframe::egui::Context, interval_ms: u64) -> (Arc<Shared>, mpsc::Sender<Cmd>) {
    let shared = Arc::new(Shared { snap: Mutex::new(Arc::new(Snapshot::default())), icons: Mutex::new(Vec::new()) });
    let (tx, rx) = mpsc::channel::<Cmd>();
    let sh = shared.clone();
    std::thread::Builder::new()
        .name("collector".into())
        .spawn(move || {
            let mut c = Collector::new(interval_ms);
            loop {
                c.tick(&sh);
                ctx.request_repaint();
                let wait = if c.visible { Duration::from_millis(c.interval_ms) } else { Duration::from_secs(5) };
                let deadline = Instant::now() + wait;
                loop {
                    let now = Instant::now();
                    if now >= deadline {
                        break;
                    }
                    match rx.recv_timeout(deadline - now) {
                        Ok(cmd) => {
                            if c.apply(cmd) {
                                break;
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            }
        })
        .expect("collector thread");
    (shared, tx)
}

#[derive(Default)]
struct PrevProc {
    cpu_time: u64,
    io: u64,
}

struct Collector {
    interval_ms: u64,
    visible: bool,
    want_services: bool,
    startup_requested: bool,
    seq: u64,
    sys: sysinfo::System,
    networks: sysinfo::Networks,
    gpus: Option<sysinfo::Gpus>,
    pdh: Option<win::Pdh>,
    pdh_created: Instant,
    proc_buf: Vec<u64>,
    devmap: win::DeviceMap,
    devmap_at: Instant,
    prev: HashMap<(u32, i64), PrevProc>,
    paths: HashMap<(u32, i64), Option<Arc<str>>>,
    descs: HashMap<Arc<str>, Arc<str>>,
    icons_done: HashSet<Arc<str>>,
    last_tick: Instant,
    hist_cpu: Ring,
    hist_mem: Ring,
    hist_cores: Vec<Ring>,
    disk_hist: HashMap<String, Ring>,
    net_hist: HashMap<String, Ring>,
    gpu_hist: HashMap<String, Ring>,
    volumes: Vec<Volume>,
    volumes_at: Option<Instant>,
    services: Arc<Vec<Service>>,
    services_at: Option<Instant>,
    start_types: HashMap<String, u32>,
    start_types_at: Option<Instant>,
    startup: Arc<Vec<StartupItem>>,
    startup_loaded: bool,
    cpu_freq: u64,
    ticks: u64,
    last_full: Option<Arc<Snapshot>>,
}

impl Collector {
    fn new(interval_ms: u64) -> Self {
        let mut sys = sysinfo::System::new().expect("sysinfo");
        sys.refresh_cpu_all();
        sys.refresh_memory();
        Self {
            interval_ms: interval_ms.max(250),
            visible: true,
            want_services: false,
            startup_requested: false,
            seq: 0,
            sys,
            networks: sysinfo::Networks::new_with_refreshed_list().unwrap_or_else(|_| sysinfo::Networks::new().expect("networks")),
            gpus: sysinfo::Gpus::new_with_refreshed_list().ok(),
            pdh: None,
            pdh_created: Instant::now(),
            proc_buf: Vec::new(),
            devmap: win::DeviceMap::new(),
            devmap_at: Instant::now(),
            prev: HashMap::new(),
            paths: HashMap::new(),
            descs: HashMap::new(),
            icons_done: HashSet::new(),
            last_tick: Instant::now(),
            hist_cpu: Ring::default(),
            hist_mem: Ring::default(),
            hist_cores: Vec::new(),
            disk_hist: HashMap::new(),
            net_hist: HashMap::new(),
            gpu_hist: HashMap::new(),
            volumes: Vec::new(),
            volumes_at: None,
            services: Arc::new(Vec::new()),
            services_at: None,
            start_types: HashMap::new(),
            start_types_at: None,
            startup: Arc::new(Vec::new()),
            startup_loaded: false,
            cpu_freq: 0,
            ticks: 0,
            last_full: None,
        }
    }

    /// Returns true when the command should trigger an immediate tick.
    fn apply(&mut self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::Interval(ms) => {
                self.interval_ms = ms.max(250);
                false
            }
            Cmd::Visible(v) => {
                let changed = v != self.visible;
                self.visible = v;
                changed && v
            }
            Cmd::WantServices(w) => {
                let now_on = w && !self.want_services;
                self.want_services = w;
                if now_on {
                    self.services_at = None;
                }
                now_on
            }
            Cmd::RefreshStartup => {
                self.startup_requested = true;
                true
            }
            Cmd::RefreshNow => {
                self.services_at = None;
                true
            }
        }
    }

    fn tick(&mut self, shared: &Shared) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_tick).as_secs_f64().max(0.05);
        self.last_tick = now;
        self.ticks += 1;
        self.seq += 1;

        // CPU + memory: cheap, always.
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        if self.ticks % 5 == 1 {
            self.sys.refresh_cpu_frequency();
            self.cpu_freq = self.sys.cpus().iter().map(|c| c.frequency()).max().unwrap_or(0);
        }
        let cpu = self.sys.global_cpu_usage();
        let cores: Vec<f32> = self.sys.cpus().iter().map(|c| c.usage()).collect();
        if self.hist_cores.len() != cores.len() {
            self.hist_cores = vec![Ring::default(); cores.len()];
        }
        self.hist_cpu.push(cpu);
        for (r, v) in self.hist_cores.iter_mut().zip(&cores) {
            r.push(*v);
        }
        let mem_total = self.sys.total_memory();
        let mem_avail = self.sys.available_memory();
        let mem_used = mem_total.saturating_sub(mem_avail);
        self.hist_mem.push(if mem_total > 0 { mem_used as f32 / mem_total as f32 * 100.0 } else { 0.0 });

        // Networks.
        self.networks.refresh(true);
        let mut nets: Vec<NetStat> = Vec::new();
        for (name, data) in self.networks.iter() {
            let name = name.to_string_lossy().into_owned();
            let lname = name.to_lowercase();
            const SKIP: [&str; 8] = ["loopback", "isatap", "teredo", "-wfp", "-qos", "-npcap", "filter", "-native"];
            if SKIP.iter().any(|s| lname.contains(s)) || (data.total_received() == 0 && data.total_transmitted() == 0) {
                continue;
            }
            let rx = data.received() as f64 / elapsed;
            let tx = data.transmitted() as f64 / elapsed;
            let hist = self.net_hist.entry(name.clone()).or_default();
            hist.push(((rx + tx) * 8.0) as f32);
            nets.push(NetStat {
                name: name.clone(),
                rx_bps: rx,
                tx_bps: tx,
                hist: hist.clone(),
                link_bps: data.receive_link_speed(),
            });
        }
        nets.sort_by(|a, b| (b.rx_bps + b.tx_bps).total_cmp(&(a.rx_bps + a.tx_bps)).then(a.name.cmp(&b.name)));
        nets.truncate(4);
        nets.sort_by(|a, b| a.name.cmp(&b.name));

        if !self.visible {
            // Light tick: keep graphs moving, skip the process walk entirely.
            let mut snap = self.last_full.as_deref().cloned().unwrap_or_default();
            snap.seq = self.seq;
            snap.cpu = cpu;
            snap.cores = cores;
            snap.mem_total = mem_total;
            snap.mem_used = mem_used;
            snap.mem_avail = mem_avail;
            snap.nets = nets;
            snap.hist_cpu = self.hist_cpu.clone();
            snap.hist_mem = self.hist_mem.clone();
            snap.hist_cores = self.hist_cores.clone();
            *shared.snap.lock().unwrap() = Arc::new(snap);
            return;
        }

        // PDH: GPU engines + physical disks. Rebuilt every 2 minutes to pick up new instances.
        if self.pdh.is_none() || self.pdh_created.elapsed() > Duration::from_secs(120) {
            self.pdh = win::Pdh::new(&[
                r"\GPU Engine(*)\Utilization Percentage",
                r"\PhysicalDisk(*)\% Idle Time",
                r"\PhysicalDisk(*)\Disk Read Bytes/sec",
                r"\PhysicalDisk(*)\Disk Write Bytes/sec",
            ]);
            self.pdh_created = Instant::now();
        } else if let Some(p) = &self.pdh {
            p.collect();
        }
        let mut gpu_by_pid: HashMap<u32, f32> = HashMap::new();
        let mut disks = Vec::new();
        if let Some(p) = &self.pdh {
            let mut per: HashMap<(u32, String), f64> = HashMap::new();
            for (inst, v) in p.values(0) {
                let pid = inst.strip_prefix("pid_").and_then(|s| s.split('_').next()).and_then(|s| s.parse::<u32>().ok());
                let eng = inst.rsplit("engtype_").next().unwrap_or("").to_string();
                if let Some(pid) = pid {
                    *per.entry((pid, eng)).or_default() += v;
                }
            }
            for ((pid, _), v) in per {
                let e = gpu_by_pid.entry(pid).or_default();
                *e = e.max(v.min(100.0) as f32);
            }
            let idle = p.values(1);
            let reads: HashMap<String, f64> = p.values(2).into_iter().collect();
            let writes: HashMap<String, f64> = p.values(3).into_iter().collect();
            for (inst, idle_pct) in idle {
                if inst == "_Total" {
                    continue;
                }
                let mut parts = inst.splitn(2, ' ');
                let num = parts.next().unwrap_or("");
                let letters = parts.next().unwrap_or("").trim();
                let name = if letters.is_empty() { format!("Disk {}", num) } else { format!("Disk {} ({})", num, letters) };
                let active = (100.0 - idle_pct).clamp(0.0, 100.0) as f32;
                let hist = self.disk_hist.entry(name.clone()).or_default();
                hist.push(active);
                disks.push(DiskStat {
                    name,
                    active,
                    read_bps: reads.get(&inst).copied().unwrap_or(0.0),
                    write_bps: writes.get(&inst).copied().unwrap_or(0.0),
                    hist: hist.clone(),
                });
            }
            disks.sort_by(|a, b| a.name.cmp(&b.name));
        }

        // GPUs (adapter level).
        let mut gpus = Vec::new();
        if let Some(g) = &mut self.gpus {
            g.refresh(true);
            for (i, gpu) in g.iter().enumerate() {
                let name = gpu.model().unwrap_or("GPU").to_string();
                if name.contains("Basic Render") {
                    continue;
                }
                let util = gpu.usage().unwrap_or(0.0).clamp(0.0, 100.0);
                let key = format!("{}#{}", name, i);
                let hist = self.gpu_hist.entry(key).or_default();
                hist.push(util);
                gpus.push(GpuStat {
                    name,
                    util,
                    mem_used: gpu.used_memory().unwrap_or(0),
                    mem_total: gpu.total_memory().unwrap_or(0),
                    hist: hist.clone(),
                });
            }
        }

        // Processes: one kernel call, no handles.
        if self.devmap_at.elapsed() > Duration::from_secs(60) {
            self.devmap = win::DeviceMap::new();
            self.devmap_at = Instant::now();
        }
        let raw = win::query_processes(&mut self.proc_buf);
        let windows = win::app_windows();
        let ncpu = cores.len().max(1) as f64;
        let elapsed_100ns = elapsed * 10_000_000.0;
        let now_ft = {
            let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() / 100).unwrap_or(0);
            (unix + 116_444_736_000_000_000) as i64
        };
        let mut seen: HashSet<(u32, i64)> = HashSet::with_capacity(raw.len());
        let mut procs = Vec::with_capacity(raw.len());
        let budget_end = Instant::now() + Duration::from_millis(60);
        let mut new_icons = Vec::new();
        for r in raw {
            let key = (r.pid, r.create_time);
            seen.insert(key);
            let prev = self.prev.entry(key).or_insert(PrevProc { cpu_time: r.cpu_time, io: r.io_read + r.io_write });
            let cpu_delta = r.cpu_time.saturating_sub(prev.cpu_time) as f64;
            let io_now = r.io_read + r.io_write;
            let io_delta = io_now.saturating_sub(prev.io) as f64;
            prev.cpu_time = r.cpu_time;
            prev.io = io_now;
            let cpu_pct = if r.pid == 0 { 0.0 } else { (cpu_delta / (elapsed_100ns * ncpu) * 100.0).clamp(0.0, 100.0) as f32 };

            let exe = self
                .paths
                .entry(key)
                .or_insert_with(|| {
                    if r.pid <= 4 {
                        return None;
                    }
                    win::image_path_nt(r.pid).map(|nt| Arc::from(self.devmap.to_dos(&nt).as_str()))
                })
                .clone();

            let name: Arc<str> = Arc::from(if r.name.is_empty() { format!("PID {}", r.pid) } else { r.name.clone() }.as_str());
            let fallback_desc = || -> Arc<str> {
                let n = name.strip_suffix(".exe").or_else(|| name.strip_suffix(".EXE")).unwrap_or(&name);
                Arc::from(n)
            };
            let desc = match &exe {
                Some(path) => {
                    if let Some(d) = self.descs.get(path) {
                        d.clone()
                    } else if Instant::now() < budget_end {
                        let d: Arc<str> = win::file_description(path).map(|s| Arc::from(s.as_str())).unwrap_or_else(fallback_desc);
                        self.descs.insert(path.clone(), d.clone());
                        d
                    } else {
                        fallback_desc()
                    }
                }
                None => fallback_desc(),
            };
            if let Some(path) = &exe {
                if !self.icons_done.contains(path) && Instant::now() < budget_end {
                    self.icons_done.insert(path.clone());
                    let img = win::exe_icon_rgba(path).map(|(w, h, rgba)| IconImg { size: [w, h], rgba });
                    new_icons.push((path.clone(), img));
                }
            }

            procs.push(Proc {
                pid: r.pid,
                created: r.create_time,
                ppid: r.ppid,
                name,
                desc,
                exe,
                cpu: cpu_pct,
                mem: r.private_ws,
                working_set: r.working_set,
                commit: r.commit,
                disk_bps: io_delta / elapsed,
                gpu: gpu_by_pid.get(&r.pid).copied().unwrap_or(0.0),
                threads: r.threads,
                handles: r.handles,
                session: r.session,
                priority: Priority::from_base(r.base_priority),
                suspended: r.suspended,
                window: windows.get(&r.pid).copied(),
                age_secs: if r.create_time > 0 { ((now_ft - r.create_time).max(0) / 10_000_000) as u64 } else { 0 },
            });
        }
        self.prev.retain(|k, _| seen.contains(k));
        self.paths.retain(|k, _| seen.contains(k));
        if !new_icons.is_empty() {
            shared.icons.lock().unwrap().extend(new_icons);
        }

        // Volumes every 30 s.
        if self.volumes_at.is_none_or(|t| t.elapsed() > Duration::from_secs(30)) {
            let d = sysinfo::Disks::new_with_refreshed_list().unwrap_or_else(|_| sysinfo::Disks::new().expect("disks"));
            self.volumes = d
                .iter()
                .map(|v| Volume {
                    mount: v.mount_point().to_string_lossy().into_owned(),
                    label: v.name().to_string_lossy().into_owned(),
                    fs: v.file_system().to_string_lossy().into_owned(),
                    total: v.total_space(),
                    avail: v.available_space(),
                    removable: v.is_removable(),
                })
                .collect();
            self.volumes_at = Some(Instant::now());
        }

        // Services every 3 s while that page is open; start types every 30 s.
        if self.want_services && self.services_at.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
            let full = self.start_types_at.is_none_or(|t| t.elapsed() > Duration::from_secs(30));
            let mut list = win::list_services(full);
            if full {
                self.start_types = list.iter().map(|s| (s.name.clone(), s.start_type)).collect();
                self.start_types_at = Some(Instant::now());
            } else {
                for s in list.iter_mut() {
                    s.start_type = self.start_types.get(&s.name).copied().unwrap_or(u32::MAX);
                }
            }
            self.services = Arc::new(list);
            self.services_at = Some(Instant::now());
        }

        if self.startup_requested {
            let list = win::list_startup();
            let mut icons = Vec::new();
            for exe in list.iter().filter_map(|i| i.exe.as_deref()) {
                let key: Arc<str> = Arc::from(exe);
                if self.icons_done.insert(key.clone()) {
                    let img = win::exe_icon_rgba(exe).map(|(w, h, rgba)| IconImg { size: [w, h], rgba });
                    icons.push((key, img));
                }
            }
            shared.icons.lock().unwrap().extend(icons);
            self.startup = Arc::new(list);
            self.startup_loaded = true;
            self.startup_requested = false;
        }

        let cpu_name = self.sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default();
        let snap = Snapshot {
            seq: self.seq,
            procs,
            cpu,
            cores,
            cpu_freq_mhz: self.cpu_freq,
            cpu_name,
            logical_cores: self.sys.cpus().len(),
            physical_cores: sysinfo::System::physical_core_count().unwrap_or(0),
            mem_total,
            mem_used,
            mem_avail,
            swap_total: self.sys.total_swap(),
            swap_used: self.sys.used_swap(),
            perf: win::perf_info(),
            uptime: sysinfo::System::uptime().unwrap_or(0),
            disks,
            nets,
            gpus,
            volumes: self.volumes.clone(),
            hist_cpu: self.hist_cpu.clone(),
            hist_mem: self.hist_mem.clone(),
            hist_cores: self.hist_cores.clone(),
            services: self.services.clone(),
            sessions: win::list_sessions(),
            startup: self.startup.clone(),
            startup_loaded: self.startup_loaded,
            services_loaded: self.services_at.is_some(),
        };
        let snap = Arc::new(snap);
        self.last_full = Some(snap.clone());
        *shared.snap.lock().unwrap() = snap;
    }
}
