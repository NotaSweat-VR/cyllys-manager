//! Thin Win32 layer.
//!
//! Process data comes from `NtQuerySystemInformation`, the same source Task Manager
//! uses: one kernel call returns every process (CPU times, memory, I/O, threads, handles,
//! session) without opening any process handle. Image paths come from the handle-free
//! `SystemProcessIdInformation` class. Nothing here ever reads another process's memory;
//! handles are opened only when the user acts (end task, priority, suspend), with the
//! narrowest access right for that action.

#![allow(non_snake_case, clippy::missing_safety_doc)]

use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::System::Performance::*;
use windows_sys::Win32::System::ProcessStatus::*;
use windows_sys::Win32::System::RemoteDesktop::*;
use windows_sys::Win32::System::Services::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Default app name; users can rename it in Settings.
pub const DEFAULT_NAME: &str = "Cylly's Manager";

// ───────────────────────────── strings ─────────────────────────────

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub unsafe fn from_wide_ptr(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0;
    while unsafe { *p.add(len) } != 0 {
        len += 1;
    }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len) })
}

fn last_error() -> String {
    let code = unsafe { GetLastError() };
    match code {
        5 => "Access denied - turn on administrator mode in Settings".into(),
        87 => "The process no longer exists".into(),
        1223 => "Cancelled".into(),
        _ => std::io::Error::from_raw_os_error(code as i32).to_string(),
    }
}

// ───────────────────────────── ntdll ─────────────────────────────

type NtQuerySystemInformationFn = unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32;
type NtProcessFn = unsafe extern "system" fn(HANDLE) -> i32;
type SetWindowCompositionAttributeFn = unsafe extern "system" fn(HWND, *mut WinCompAttrData) -> i32;

struct Dyn {
    query_system_information: Option<NtQuerySystemInformationFn>,
    suspend: Option<NtProcessFn>,
    resume: Option<NtProcessFn>,
    set_wca: Option<SetWindowCompositionAttributeFn>,
}

fn dynfns() -> &'static Dyn {
    static D: OnceLock<Dyn> = OnceLock::new();
    D.get_or_init(|| unsafe {
        let ntdll = GetModuleHandleW(wide("ntdll.dll").as_ptr());
        let user32 = LoadLibraryW(wide("user32.dll").as_ptr());
        let get = |m: HMODULE, n: &[u8]| -> Option<unsafe extern "system" fn() -> isize> {
            if m.is_null() { None } else { GetProcAddress(m, n.as_ptr()) }
        };
        Dyn {
            query_system_information: get(ntdll, b"NtQuerySystemInformation\0")
                .map(|f| std::mem::transmute::<_, NtQuerySystemInformationFn>(f)),
            suspend: get(ntdll, b"NtSuspendProcess\0").map(|f| std::mem::transmute::<_, NtProcessFn>(f)),
            resume: get(ntdll, b"NtResumeProcess\0").map(|f| std::mem::transmute::<_, NtProcessFn>(f)),
            set_wca: get(user32, b"SetWindowCompositionAttribute\0")
                .map(|f| std::mem::transmute::<_, SetWindowCompositionAttributeFn>(f)),
        }
    })
}

const PDH_FMT_NOCAP100: u32 = 0x0000_8000;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
const SYSTEM_PROCESS_INFORMATION_CLASS: u32 = 5;
const SYSTEM_PROCESS_ID_INFORMATION_CLASS: u32 = 88;

#[repr(C)]
#[derive(Clone, Copy)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *mut u16,
}

#[repr(C)]
struct SystemProcessInformation {
    next_entry_offset: u32,
    number_of_threads: u32,
    working_set_private_size: i64,
    hard_fault_count: u32,
    number_of_threads_high_watermark: u32,
    cycle_time: u64,
    create_time: i64,
    user_time: i64,
    kernel_time: i64,
    image_name: UnicodeString,
    base_priority: i32,
    unique_process_id: usize,
    inherited_from_unique_process_id: usize,
    handle_count: u32,
    session_id: u32,
    unique_process_key: usize,
    peak_virtual_size: usize,
    virtual_size: usize,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_page_count: usize,
    read_operation_count: i64,
    write_operation_count: i64,
    other_operation_count: i64,
    read_transfer_count: i64,
    write_transfer_count: i64,
    other_transfer_count: i64,
}

#[repr(C)]
struct SystemThreadInformation {
    kernel_time: i64,
    user_time: i64,
    create_time: i64,
    wait_time: u32,
    start_address: *mut c_void,
    client_pid: usize,
    client_tid: usize,
    priority: i32,
    base_priority: i32,
    context_switches: u32,
    thread_state: u32,
    wait_reason: u32,
}

/// One process as reported by the kernel.
#[derive(Clone, Debug, Default)]
pub struct RawProc {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
    pub threads: u32,
    pub handles: u32,
    pub session: u32,
    pub base_priority: i32,
    pub create_time: i64,
    /// User + kernel CPU time, 100 ns units.
    pub cpu_time: u64,
    pub private_ws: u64,
    pub working_set: u64,
    pub commit: u64,
    pub io_read: u64,
    pub io_write: u64,
    pub io_other: u64,
    pub suspended: bool,
}

/// Enumerates every process with a single `NtQuerySystemInformation` call.
pub fn query_processes(buf: &mut Vec<u64>) -> Vec<RawProc> {
    let Some(qsi) = dynfns().query_system_information else { return Vec::new() };
    if buf.is_empty() {
        buf.resize(512 * 1024 / 8, 0);
    }
    loop {
        let mut needed = 0u32;
        let status = unsafe {
            qsi(
                SYSTEM_PROCESS_INFORMATION_CLASS,
                buf.as_mut_ptr() as *mut c_void,
                (buf.len() * 8) as u32,
                &mut needed,
            )
        };
        if status == STATUS_INFO_LENGTH_MISMATCH {
            let want = (needed as usize + 64 * 1024).max(buf.len() * 8 * 2);
            buf.resize(want / 8 + 1, 0);
            continue;
        }
        if status < 0 {
            return Vec::new();
        }
        break;
    }

    let mut out = Vec::with_capacity(400);
    let base = buf.as_ptr() as *const u8;
    let mut offset = 0usize;
    loop {
        unsafe {
            let p = &*(base.add(offset) as *const SystemProcessInformation);
            let pid = p.unique_process_id as u32;
            let name = if p.image_name.buffer.is_null() {
                match pid {
                    0 => "System Idle Process".to_string(),
                    _ => String::new(),
                }
            } else {
                let s = std::slice::from_raw_parts(p.image_name.buffer, p.image_name.length as usize / 2);
                String::from_utf16_lossy(s)
            };
            // A process is "suspended" when every thread is waiting with reason Suspended.
            let threads_ptr = base.add(offset + size_of::<SystemProcessInformation>()) as *const SystemThreadInformation;
            let n = p.number_of_threads as usize;
            let suspended = n > 0
                && pid > 4
                && (0..n).all(|i| {
                    let t = &*threads_ptr.add(i);
                    t.thread_state == 5 && t.wait_reason == 5
                });
            out.push(RawProc {
                pid,
                ppid: p.inherited_from_unique_process_id as u32,
                name,
                threads: p.number_of_threads,
                handles: p.handle_count,
                session: p.session_id,
                base_priority: p.base_priority,
                create_time: p.create_time,
                cpu_time: (p.user_time + p.kernel_time) as u64,
                private_ws: p.working_set_private_size as u64,
                working_set: p.working_set_size as u64,
                commit: p.private_page_count as u64,
                io_read: p.read_transfer_count as u64,
                io_write: p.write_transfer_count as u64,
                io_other: p.other_transfer_count as u64,
                suspended,
            });
            if p.next_entry_offset == 0 {
                break;
            }
            offset += p.next_entry_offset as usize;
        }
    }
    out
}

#[repr(C)]
struct SystemProcessIdInformation {
    process_id: usize,
    image_name: UnicodeString,
}

/// NT image path (\Device\HarddiskVolumeN\...) of a process, without opening it.
pub fn image_path_nt(pid: u32) -> Option<String> {
    let qsi = dynfns().query_system_information?;
    let mut buf: Vec<u16> = vec![0; 300];
    for _ in 0..3 {
        let mut info = SystemProcessIdInformation {
            process_id: pid as usize,
            image_name: UnicodeString {
                length: 0,
                maximum_length: (buf.len() * 2).min(u16::MAX as usize) as u16,
                buffer: buf.as_mut_ptr(),
            },
        };
        let status = unsafe {
            qsi(
                SYSTEM_PROCESS_ID_INFORMATION_CLASS,
                &mut info as *mut _ as *mut c_void,
                size_of::<SystemProcessIdInformation>() as u32,
                null_mut(),
            )
        };
        if status >= 0 {
            let len = info.image_name.length as usize / 2;
            return Some(String::from_utf16_lossy(&buf[..len.min(buf.len())]));
        }
        if status == STATUS_INFO_LENGTH_MISMATCH && (info.image_name.maximum_length as usize) > buf.len() * 2 {
            buf.resize(info.image_name.maximum_length as usize / 2 + 1, 0);
            continue;
        }
        return None;
    }
    None
}

/// Maps \Device\HarddiskVolumeN prefixes to drive letters.
pub struct DeviceMap(Vec<(String, String)>);

impl DeviceMap {
    pub fn new() -> Self {
        let mut v = Vec::new();
        for letter in b'A'..=b'Z' {
            let drive = format!("{}:", letter as char);
            let mut target = [0u16; 512];
            let n = unsafe { QueryDosDeviceW(wide(&drive).as_ptr(), target.as_mut_ptr(), target.len() as u32) };
            if n > 0 {
                v.push((from_wide(&target), drive));
            }
        }
        Self(v)
    }
    pub fn to_dos(&self, nt: &str) -> String {
        for (dev, drive) in &self.0 {
            if nt.len() > dev.len() && nt.starts_with(dev.as_str()) && nt.as_bytes()[dev.len()] == b'\\' {
                return format!("{}{}", drive, &nt[dev.len()..]);
            }
        }
        if let Some(rest) = nt.strip_prefix("\\??\\") {
            return rest.to_string();
        }
        nt.to_string()
    }
}

// ───────────────────────────── file metadata & icons ─────────────────────────────

/// FileDescription from the exe's version resource ("Google Chrome", "Windows Explorer"...).
pub fn file_description(path: &str) -> Option<String> {
    unsafe {
        let w = wide(path);
        let mut handle = 0u32;
        let size = GetFileVersionInfoSizeW(w.as_ptr(), &mut handle);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(w.as_ptr(), 0, size, data.as_mut_ptr() as *mut c_void) == 0 {
            return None;
        }
        let mut langs: Vec<(u16, u16)> = Vec::new();
        let mut ptr: *mut c_void = null_mut();
        let mut len = 0u32;
        if VerQueryValueW(
            data.as_ptr() as *const c_void,
            wide("\\VarFileInfo\\Translation").as_ptr(),
            &mut ptr,
            &mut len,
        ) != 0
            && !ptr.is_null()
        {
            let pairs = std::slice::from_raw_parts(ptr as *const u16, len as usize / 2);
            for c in pairs.chunks_exact(2) {
                langs.push((c[0], c[1]));
            }
        }
        langs.extend([(0x0409, 0x04B0), (0x0409, 0x04E4), (0x0000, 0x04B0)]);
        for (lang, cp) in langs {
            let sub = format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", lang, cp);
            let mut p: *mut c_void = null_mut();
            let mut l = 0u32;
            if VerQueryValueW(data.as_ptr() as *const c_void, wide(&sub).as_ptr(), &mut p, &mut l) != 0
                && !p.is_null()
                && l > 1
            {
                let s = from_wide(std::slice::from_raw_parts(p as *const u16, l as usize));
                let s = s.trim().to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
        None
    }
}

/// The exe's main icon as a 32x32 RGBA image.
pub fn exe_icon_rgba(path: &str) -> Option<(usize, usize, Vec<u8>)> {
    unsafe {
        let w = wide(path);
        let mut large: HICON = null_mut();
        let n = ExtractIconExW(w.as_ptr(), 0, &mut large, null_mut(), 1);
        if n == 0 || large.is_null() {
            return None;
        }
        let r = icon_to_rgba(large);
        DestroyIcon(large);
        r
    }
}

unsafe fn icon_to_rgba(icon: HICON) -> Option<(usize, usize, Vec<u8>)> {
    unsafe {
        let mut ii: ICONINFO = zeroed();
        if GetIconInfo(icon, &mut ii) == 0 {
            return None;
        }
        let cleanup = |ii: &ICONINFO| {
            if !ii.hbmColor.is_null() {
                DeleteObject(ii.hbmColor);
            }
            if !ii.hbmMask.is_null() {
                DeleteObject(ii.hbmMask);
            }
        };
        if ii.hbmColor.is_null() {
            cleanup(&ii);
            return None;
        }
        let mut bm: BITMAP = zeroed();
        GetObjectW(ii.hbmColor, size_of::<BITMAP>() as i32, &mut bm as *mut _ as *mut c_void);
        let (w, h) = (bm.bmWidth.max(1) as usize, bm.bmHeight.max(1) as usize);
        let dc = CreateCompatibleDC(null_mut());
        let read = |hbm: HBITMAP| -> Vec<u8> {
            let mut bi: BITMAPINFO = zeroed();
            bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w as i32;
            bi.bmiHeader.biHeight = -(h as i32);
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut px = vec![0u8; w * h * 4];
            GetDIBits(dc, hbm, 0, h as u32, px.as_mut_ptr() as *mut c_void, &mut bi, DIB_RGB_COLORS);
            px
        };
        let mut px = read(ii.hbmColor);
        let has_alpha = px.chunks_exact(4).any(|p| p[3] != 0);
        if !has_alpha {
            let mask = if ii.hbmMask.is_null() { Vec::new() } else { read(ii.hbmMask) };
            for (i, p) in px.chunks_exact_mut(4).enumerate() {
                let transparent = mask.get(i * 4).copied().unwrap_or(0) != 0;
                p[3] = if transparent { 0 } else { 255 };
            }
        }
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2); // BGRA -> RGBA
        }
        DeleteDC(dc);
        cleanup(&ii);
        Some((w, h, px))
    }
}

// ───────────────────────────── windows of other apps ─────────────────────────────

/// pid -> first visible top-level window. A process with one is an "app" (like Task Manager's Apps group).
pub fn app_windows() -> HashMap<u32, isize> {
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> windows_sys::core::BOOL {
        unsafe {
            let map = &mut *(lp as *mut HashMap<u32, isize>);
            if IsWindowVisible(hwnd) == 0 || !GetWindow(hwnd, GW_OWNER).is_null() || GetWindowTextLengthW(hwnd) == 0 {
                return 1;
            }
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if ex & WS_EX_TOOLWINDOW != 0 {
                return 1;
            }
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, &mut cloaked as *mut _ as *mut c_void, 4);
            if cloaked != 0 {
                return 1;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            map.entry(pid).or_insert(hwnd as isize);
            1
        }
    }
    let mut map: HashMap<u32, isize> = HashMap::new();
    unsafe { EnumWindows(Some(cb), &mut map as *mut _ as LPARAM) };
    map
}

pub fn switch_to_window(hwnd: isize) {
    unsafe {
        let h = hwnd as HWND;
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h);
    }
}

/// Finds this process's own main window (the window whose title is `title`).
pub fn own_window(title: &str) -> Option<isize> {
    struct Ctx {
        title: String,
        out: Option<isize>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> windows_sys::core::BOOL {
        unsafe {
            let ctx = &mut *(lp as *mut Ctx);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == GetCurrentProcessId() && GetWindow(hwnd, GW_OWNER).is_null() {
                let mut buf = [0u16; 256];
                let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), 256);
                if n > 0 && String::from_utf16_lossy(&buf[..n as usize]) == ctx.title {
                    ctx.out = Some(hwnd as isize);
                    return 0;
                }
            }
            1
        }
    }
    let mut ctx = Ctx { title: title.to_string(), out: None };
    unsafe { EnumWindows(Some(cb), &mut ctx as *mut _ as LPARAM) };
    ctx.out
}

/// Brings an already running instance to the front. The other instance is found by its exe
/// (handle-free), not its title, because the app name can be changed in Settings.
pub fn focus_existing_instance() -> bool {
    struct Ctx {
        exe: String,
        me: u32,
        out: Option<HWND>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> windows_sys::core::BOOL {
        unsafe {
            let ctx = &mut *(lp as *mut Ctx);
            if !GetWindow(hwnd, GW_OWNER).is_null() || GetWindowTextLengthW(hwnd) == 0 {
                return 1;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == ctx.me {
                return 1;
            }
            if let Some(path) = image_path_nt(pid) {
                let name = path.rsplit('\\').next().unwrap_or("").to_lowercase();
                if name == ctx.exe {
                    ctx.out = Some(hwnd);
                    return 0;
                }
            }
            1
        }
    }
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|f| f.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
    let mut ctx = Ctx { exe, me: unsafe { GetCurrentProcessId() }, out: None };
    unsafe { EnumWindows(Some(cb), &mut ctx as *mut _ as LPARAM) };
    let Some(h) = ctx.out else { return false };
    unsafe {
        ShowWindow(h, SW_SHOW);
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h);
    }
    true
}

// ───────────────────────────── single instance ─────────────────────────────

pub struct SingleInstance(HANDLE);
unsafe impl Send for SingleInstance {}

/// Returns None when another instance already owns the mutex. With `wait`, waits up to
/// ten seconds for it to exit first (used when restarting as administrator).
pub fn single_instance(wait: bool) -> Option<SingleInstance> {
    unsafe {
        // CYLLY_TEST_INSTANCE gives test copies their own lock so they don't hand off to a running copy.
        let name = format!("Local\\CyllysManager.Singleton{}", std::env::var("CYLLY_TEST_INSTANCE").unwrap_or_default());
        let h = CreateMutexW(null(), 1, wide(&name).as_ptr());
        if h.is_null() {
            return Some(SingleInstance(h));
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if wait {
                let r = WaitForSingleObject(h, 10_000);
                if r == WAIT_OBJECT_0 || r == WAIT_ABANDONED {
                    return Some(SingleInstance(h));
                }
            }
            CloseHandle(h);
            return None;
        }
        Some(SingleInstance(h))
    }
}

// ───────────────────────────── process actions ─────────────────────────────

fn with_process<T>(pid: u32, access: u32, f: impl FnOnce(HANDLE) -> Result<T, String>) -> Result<T, String> {
    unsafe {
        let h = OpenProcess(access, 0, pid);
        if h.is_null() {
            return Err(last_error());
        }
        let r = f(h);
        CloseHandle(h);
        r
    }
}

pub fn end_process(pid: u32) -> Result<(), String> {
    with_process(pid, PROCESS_TERMINATE, |h| unsafe {
        if TerminateProcess(h, 1) == 0 { Err(last_error()) } else { Ok(()) }
    })
}

pub fn set_suspended(pid: u32, suspend: bool) -> Result<(), String> {
    let d = dynfns();
    let f = if suspend { d.suspend } else { d.resume }.ok_or("Not supported")?;
    with_process(pid, PROCESS_SUSPEND_RESUME, |h| unsafe {
        let st = f(h);
        if st < 0 { Err(format!("Failed (NTSTATUS 0x{:08X})", st as u32)) } else { Ok(()) }
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Priority {
    Idle,
    BelowNormal,
    Normal,
    AboveNormal,
    High,
    Realtime,
}

impl Priority {
    pub const ALL: [Priority; 6] = [
        Priority::Realtime,
        Priority::High,
        Priority::AboveNormal,
        Priority::Normal,
        Priority::BelowNormal,
        Priority::Idle,
    ];
    pub fn from_base(base: i32) -> Self {
        match base {
            ..=4 => Priority::Idle,
            5..=6 => Priority::BelowNormal,
            7..=8 => Priority::Normal,
            9..=10 => Priority::AboveNormal,
            11..=15 => Priority::High,
            _ => Priority::Realtime,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Priority::Idle => "Low",
            Priority::BelowNormal => "Below normal",
            Priority::Normal => "Normal",
            Priority::AboveNormal => "Above normal",
            Priority::High => "High",
            Priority::Realtime => "Realtime",
        }
    }
    fn class(self) -> u32 {
        match self {
            Priority::Idle => IDLE_PRIORITY_CLASS,
            Priority::BelowNormal => BELOW_NORMAL_PRIORITY_CLASS,
            Priority::Normal => NORMAL_PRIORITY_CLASS,
            Priority::AboveNormal => ABOVE_NORMAL_PRIORITY_CLASS,
            Priority::High => HIGH_PRIORITY_CLASS,
            Priority::Realtime => REALTIME_PRIORITY_CLASS,
        }
    }
}

pub fn set_priority(pid: u32, p: Priority) -> Result<(), String> {
    with_process(pid, PROCESS_SET_INFORMATION, |h| unsafe {
        if SetPriorityClass(h, p.class()) == 0 { Err(last_error()) } else { Ok(()) }
    })
}

// ───────────────────────────── shell ─────────────────────────────

pub fn shell_open(file: &str, params: Option<&str>, verb: &str) -> Result<(), String> {
    unsafe {
        let f = wide(file);
        let p = params.map(wide);
        let v = wide(verb);
        let mut info: SHELLEXECUTEINFOW = zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOASYNC | if verb == "properties" { SEE_MASK_INVOKEIDLIST } else { 0 };
        info.lpVerb = v.as_ptr();
        info.lpFile = f.as_ptr();
        info.lpParameters = p.as_ref().map_or(null(), |p| p.as_ptr());
        info.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut info) == 0 { Err(last_error()) } else { Ok(()) }
    }
}

pub fn open_file_location(path: &str) {
    let _ = shell_open("explorer.exe", Some(&format!("/select,\"{}\"", path)), "open");
}

pub fn open_properties(path: &str) {
    let _ = shell_open(path, None, "properties");
}

pub fn search_online(query: &str) {
    let q: String = query
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{:02X}", b),
        })
        .collect();
    let _ = shell_open(&format!("https://www.bing.com/search?q={}", q), None, "open");
}

/// "Run new task": first token is the program, the rest are its arguments.
pub fn run_task(cmdline: &str, admin: bool) -> Result<(), String> {
    let cmdline = cmdline.trim();
    if cmdline.is_empty() {
        return Err("Type a program, folder, document or website".into());
    }
    let (file, rest) = if let Some(stripped) = cmdline.strip_prefix('"') {
        match stripped.find('"') {
            Some(end) => (&stripped[..end], stripped[end + 1..].trim()),
            None => (stripped, ""),
        }
    } else {
        match cmdline.find(' ') {
            Some(i) => (&cmdline[..i], cmdline[i + 1..].trim()),
            None => (cmdline, ""),
        }
    };
    shell_open(file, if rest.is_empty() { None } else { Some(rest) }, if admin { "runas" } else { "open" })
}

/// Releases pages nobody is using (mostly GPU-driver start-up memory) back to Windows.
/// Pages that are still needed simply fault back in.
pub fn trim_memory() {
    unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}

pub fn is_elevated() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

/// Runs a program elevated (UAC prompt), hidden, and waits for it. Returns its exit code.
pub fn run_elevated_wait(file: &str, params: &str) -> Result<u32, String> {
    unsafe {
        let f = wide(file);
        let p = wide(params);
        let v = wide("runas");
        let mut info: SHELLEXECUTEINFOW = zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
        info.lpVerb = v.as_ptr();
        info.lpFile = f.as_ptr();
        info.lpParameters = p.as_ptr();
        info.nShow = SW_HIDE;
        if ShellExecuteExW(&mut info) == 0 {
            return Err(last_error());
        }
        if info.hProcess.is_null() {
            return Ok(0);
        }
        WaitForSingleObject(info.hProcess, 30_000);
        let mut code = 0u32;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        Ok(code)
    }
}

pub fn restart_as_admin() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    shell_open(&exe.to_string_lossy(), Some("--setup-admin"), "runas")
}

// ───────────────────────────── glass window ─────────────────────────────

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
pub struct WinCompAttrData {
    attribute: u32,
    data: *mut c_void,
    size: usize,
}

/// Blurs whatever is behind the window (Windows 10/11 "blur behind").
pub fn enable_blur(hwnd: isize, on: bool) {
    let Some(set) = dynfns().set_wca else { return };
    let mut policy = AccentPolicy {
        accent_state: if on { 3 } else { 0 }, // ACCENT_ENABLE_BLURBEHIND
        accent_flags: 0,
        gradient_color: 0,
        animation_id: 0,
    };
    let mut data = WinCompAttrData {
        attribute: 19, // WCA_ACCENT_POLICY
        data: &mut policy as *mut _ as *mut c_void,
        size: size_of::<AccentPolicy>(),
    };
    unsafe { set(hwnd as HWND, &mut data) };
}

pub fn windows_build() -> u32 {
    sysinfo::System::kernel_version()
        .ok()
        .and_then(|v| v.split('.').next_back().and_then(|s| s.parse().ok()))
        .unwrap_or(19045)
}

/// Rounds the window's corners. Windows 11 does it natively (anti-aliased); on Windows 10
/// a window region clips the corners (and the blur) instead.
pub fn round_corners(hwnd: isize, width: i32, height: i32, radius: i32, maximized: bool) {
    unsafe {
        let h = hwnd as HWND;
        if windows_build() >= 22000 {
            let pref: u32 = if maximized { 1 } else { 2 }; // DWMWCP_DONOTROUND / DWMWCP_ROUND
            DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &pref as *const _ as *const c_void, 4);
            return;
        }
        // The region is in window coordinates. A borderless resizable window on Windows 10 still
        // has a thin frame strip above the client area (it shows as a white line), so clip to
        // exactly the client area.
        let _ = (width, height);
        let mut wr: RECT = zeroed();
        let mut cr: RECT = zeroed();
        GetWindowRect(h, &mut wr);
        GetClientRect(h, &mut cr);
        let mut origin = POINT { x: 0, y: 0 };
        ClientToScreen(h, &mut origin);
        let (x0, y0) = (origin.x - wr.left, origin.y - wr.top);
        let (x1, y1) = (x0 + cr.right, y0 + cr.bottom);
        let rgn = if maximized {
            CreateRectRgn(x0, y0, x1, y1)
        } else {
            CreateRoundRectRgn(x0, y0, x1 + 1, y1 + 1, radius, radius)
        };
        if SetWindowRgn(h, rgn, 1) == 0 {
            DeleteObject(rgn);
        }
    }
}

// ───────────────────────────── system counters ─────────────────────────────

#[derive(Clone, Copy, Default, Debug)]
pub struct PerfInfo {
    pub commit_total: u64,
    pub commit_limit: u64,
    pub system_cache: u64,
    pub kernel_paged: u64,
    pub kernel_nonpaged: u64,
    pub handles: u32,
    pub processes: u32,
    pub threads: u32,
}

pub fn perf_info() -> PerfInfo {
    unsafe {
        let mut pi: PERFORMANCE_INFORMATION = zeroed();
        pi.cb = size_of::<PERFORMANCE_INFORMATION>() as u32;
        if GetPerformanceInfo(&mut pi, pi.cb) == 0 {
            return PerfInfo::default();
        }
        let page = pi.PageSize as u64;
        PerfInfo {
            commit_total: pi.CommitTotal as u64 * page,
            commit_limit: pi.CommitLimit as u64 * page,
            system_cache: pi.SystemCache as u64 * page,
            kernel_paged: pi.KernelPaged as u64 * page,
            kernel_nonpaged: pi.KernelNonpaged as u64 * page,
            handles: pi.HandleCount,
            processes: pi.ProcessCount,
            threads: pi.ThreadCount,
        }
    }
}

/// A PDH query with wildcard counters (GPU engines, physical disks).
pub struct Pdh {
    query: PDH_HQUERY,
    counters: Vec<PDH_HCOUNTER>,
}

unsafe impl Send for Pdh {}

impl Pdh {
    pub fn new(paths: &[&str]) -> Option<Self> {
        unsafe {
            let mut q: PDH_HQUERY = null_mut();
            if PdhOpenQueryW(null(), 0, &mut q) != 0 {
                return None;
            }
            let mut counters = Vec::new();
            for p in paths {
                let mut c: PDH_HCOUNTER = null_mut();
                if PdhAddEnglishCounterW(q, wide(p).as_ptr(), 0, &mut c) != 0 {
                    c = null_mut();
                }
                counters.push(c);
            }
            PdhCollectQueryData(q);
            Some(Self { query: q, counters })
        }
    }

    pub fn collect(&self) {
        unsafe { PdhCollectQueryData(self.query) };
    }

    /// (instance name, value) for every instance of counter `i`.
    pub fn values(&self, i: usize) -> Vec<(String, f64)> {
        let Some(&c) = self.counters.get(i) else { return Vec::new() };
        if c.is_null() {
            return Vec::new();
        }
        unsafe {
            let mut size = 0u32;
            let mut count = 0u32;
            let st = PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE | PDH_FMT_NOCAP100, &mut size, &mut count, null_mut());
            if st != PDH_MORE_DATA as u32 || size == 0 {
                return Vec::new();
            }
            let mut buf = vec![0u64; size as usize / 8 + 1];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE | PDH_FMT_NOCAP100, &mut size, &mut count, items) != 0 {
                return Vec::new();
            }
            (0..count as usize)
                .filter_map(|k| {
                    let it = &*items.add(k);
                    if it.FmtValue.CStatus != 0 {
                        return None;
                    }
                    Some((from_wide_ptr(it.szName), it.FmtValue.Anonymous.doubleValue))
                })
                .collect()
        }
    }
}

impl Drop for Pdh {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

// ───────────────────────────── services ─────────────────────────────

#[derive(Clone, Debug)]
pub struct Service {
    pub name: String,
    pub display: String,
    pub pid: u32,
    pub state: u32,
    pub start_type: u32,
}

impl Service {
    pub fn state_label(&self) -> &'static str {
        match self.state {
            1 => "Stopped",
            2 => "Starting",
            3 => "Stopping",
            4 => "Running",
            5 => "Resuming",
            6 => "Pausing",
            7 => "Paused",
            _ => "Unknown",
        }
    }
    pub fn start_label(&self) -> &'static str {
        match self.start_type {
            0 => "Boot",
            1 => "System",
            2 => "Automatic",
            3 => "Manual",
            4 => "Disabled",
            _ => "",
        }
    }
}

pub fn list_services(with_start_type: bool) -> Vec<Service> {
    let mut out = Vec::new();
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_ENUMERATE_SERVICE | SC_MANAGER_CONNECT);
        if scm.is_null() {
            return out;
        }
        let mut buf: Vec<u64> = vec![0; 64 * 1024 / 8];
        let mut resume = 0u32;
        loop {
            let mut needed = 0u32;
            let mut count = 0u32;
            let ok = EnumServicesStatusExW(
                scm,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                buf.as_mut_ptr() as *mut u8,
                (buf.len() * 8) as u32,
                &mut needed,
                &mut count,
                &mut resume,
                null(),
            );
            let items = buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW;
            for i in 0..count as usize {
                let s = &*items.add(i);
                out.push(Service {
                    name: from_wide_ptr(s.lpServiceName),
                    display: from_wide_ptr(s.lpDisplayName),
                    pid: s.ServiceStatusProcess.dwProcessId,
                    state: s.ServiceStatusProcess.dwCurrentState,
                    start_type: u32::MAX,
                });
            }
            if ok != 0 {
                break;
            }
            if GetLastError() != ERROR_MORE_DATA {
                break;
            }
            if needed as usize > buf.len() * 8 {
                buf.resize(needed as usize / 8 + 1, 0);
            }
        }
        if with_start_type {
            let mut cfg_buf: Vec<u64> = vec![0; 8192 / 8];
            for s in out.iter_mut() {
                let h = OpenServiceW(scm, wide(&s.name).as_ptr(), SERVICE_QUERY_CONFIG);
                if h.is_null() {
                    continue;
                }
                let mut needed = 0u32;
                if QueryServiceConfigW(
                    h,
                    cfg_buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW,
                    (cfg_buf.len() * 8) as u32,
                    &mut needed,
                ) != 0
                {
                    s.start_type = (*(cfg_buf.as_ptr() as *const QUERY_SERVICE_CONFIGW)).dwStartType;
                }
                CloseServiceHandle(h);
            }
        }
        CloseServiceHandle(scm);
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

pub fn control_service(name: &str, start: bool) -> Result<(), String> {
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return Err(last_error());
        }
        let access = if start { SERVICE_START } else { SERVICE_STOP } | SERVICE_QUERY_STATUS;
        let h = OpenServiceW(scm, wide(name).as_ptr(), access);
        if h.is_null() {
            let e = last_error();
            CloseServiceHandle(scm);
            return Err(e);
        }
        let ok = if start {
            StartServiceW(h, 0, null())
        } else {
            let mut st: SERVICE_STATUS = zeroed();
            ControlService(h, SERVICE_CONTROL_STOP, &mut st)
        };
        let r = if ok == 0 { Err(last_error()) } else { Ok(()) };
        CloseServiceHandle(h);
        CloseServiceHandle(scm);
        r
    }
}

// ───────────────────────────── users / sessions ─────────────────────────────

#[derive(Clone, Debug)]
pub struct Session {
    pub id: u32,
    pub user: String,
    pub station: String,
    pub state: &'static str,
}

pub fn list_sessions() -> Vec<Session> {
    let mut out = Vec::new();
    unsafe {
        let mut info: *mut WTS_SESSION_INFOW = null_mut();
        let mut count = 0u32;
        if WTSEnumerateSessionsW(null_mut(), 0, 1, &mut info, &mut count) == 0 {
            return out;
        }
        for i in 0..count as usize {
            let s = &*info.add(i);
            let mut buf: windows_sys::core::PWSTR = null_mut();
            let mut bytes = 0u32;
            let user = if WTSQuerySessionInformationW(null_mut(), s.SessionId, WTSUserName, &mut buf, &mut bytes) != 0 {
                let u = from_wide_ptr(buf);
                WTSFreeMemory(buf as *mut c_void);
                u
            } else {
                String::new()
            };
            let state = match s.State {
                0 => "Active",
                1 => "Connected",
                4 => "Disconnected",
                5 => "Idle",
                6 => "Listening",
                _ => "Other",
            };
            out.push(Session { id: s.SessionId, user, station: from_wide_ptr(s.pWinStationName), state });
        }
        WTSFreeMemory(info as *mut c_void);
    }
    out
}

// ───────────────────────────── registry: start-up & Task Manager hook ─────────────────────────────

use winreg::enums::*;
use winreg::{RegKey, RegValue};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "CyllysManager";
pub const IFEO_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe";

fn exe_path() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn set_run_at_startup(on: bool) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(RUN_KEY).map_err(|e| e.to_string())?;
    if on {
        key.set_value(RUN_VALUE, &format!("\"{}\" --startup", exe_path())).map_err(|e| e.to_string())
    } else {
        match key.delete_value(RUN_VALUE) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

pub fn runs_at_startup() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>(RUN_VALUE))
        .is_ok()
}

/// The Debugger value Windows uses to redirect taskmgr.exe (also Ctrl+Shift+Esc), if set.
pub fn task_manager_hook() -> Option<String> {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(IFEO_KEY)
        .and_then(|k| k.get_value::<String, _>("Debugger"))
        .ok()
        .filter(|s| !s.trim().is_empty())
}

pub fn task_manager_replaced_by_us() -> bool {
    task_manager_hook().is_some_and(|d| d.to_lowercase().contains(&exe_path().to_lowercase()))
}

/// Points taskmgr.exe at this exe (or removes the redirect). Needs admin rights: when not
/// elevated, runs reg.exe through a UAC prompt.
pub fn set_replace_task_manager(on: bool) -> Result<(), String> {
    let exe = exe_path();
    if is_elevated() {
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        if on {
            let (k, _) = hklm.create_subkey(IFEO_KEY).map_err(|e| e.to_string())?;
            k.set_value("Debugger", &format!("\"{}\"", exe)).map_err(|e| e.to_string())?;
        } else if let Ok(k) = hklm.open_subkey_with_flags(IFEO_KEY, KEY_SET_VALUE) {
            let _ = k.delete_value("Debugger");
        }
    } else {
        let key = format!("HKLM\\{}", IFEO_KEY);
        let params = if on {
            format!("add \"{}\" /v Debugger /t REG_SZ /d \"\\\"{}\\\"\" /f", key, exe)
        } else {
            format!("delete \"{}\" /v Debugger /f", key)
        };
        let reg = format!("{}\\System32\\reg.exe", std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()));
        run_elevated_wait(&reg, &params)?;
    }
    let now = task_manager_replaced_by_us();
    if now == on { Ok(()) } else { Err("Windows did not apply the change".into()) }
}

// ───────────────────────────── start-up apps ─────────────────────────────

#[derive(Clone, Debug)]
pub struct StartupItem {
    pub name: String,
    /// The registry value / file name the StartupApproved entry is keyed by.
    pub value_name: String,
    pub command: String,
    pub exe: Option<String>,
    pub source: StartupSource,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupSource {
    UserRun,
    MachineRun,
    MachineRun32,
    UserFolder,
    CommonFolder,
}

impl StartupSource {
    pub fn label(self) -> &'static str {
        match self {
            StartupSource::UserRun => "Registry (you)",
            StartupSource::MachineRun => "Registry (all users)",
            StartupSource::MachineRun32 => "Registry (all users, 32-bit)",
            StartupSource::UserFolder => "Startup folder (you)",
            StartupSource::CommonFolder => "Startup folder (all users)",
        }
    }
    fn approved_key(self) -> (winreg::HKEY, String) {
        const BASE: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\";
        let (root, leaf) = match self {
            StartupSource::UserRun => (HKEY_CURRENT_USER, "Run"),
            StartupSource::MachineRun => (HKEY_LOCAL_MACHINE, "Run"),
            StartupSource::MachineRun32 => (HKEY_LOCAL_MACHINE, "Run32"),
            StartupSource::UserFolder => (HKEY_CURRENT_USER, "StartupFolder"),
            StartupSource::CommonFolder => (HKEY_LOCAL_MACHINE, "StartupFolder"),
        };
        (root, format!("{}{}", BASE, leaf))
    }
    pub fn needs_admin(self) -> bool {
        !matches!(self, StartupSource::UserRun | StartupSource::UserFolder)
    }
}

/// Pulls the program path out of a command line like `"C:\x\y.exe" --flag`.
pub fn exe_from_command(cmd: &str) -> Option<String> {
    let c = cmd.trim();
    let raw = if let Some(s) = c.strip_prefix('"') {
        s.split('"').next()?.to_string()
    } else {
        let lower = c.to_lowercase();
        match lower.find(".exe") {
            Some(i) => c[..i + 4].to_string(),
            None => c.split(' ').next()?.to_string(),
        }
    };
    let expanded = expand_env(&raw);
    if std::path::Path::new(&expanded).exists() { Some(expanded) } else { None }
}

fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var = &after[..end];
            out.push_str(&std::env::var(var).unwrap_or_else(|_| format!("%{}%", var)));
            rest = &after[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

fn approved_state(source: StartupSource, name: &str) -> bool {
    let (root, path) = source.approved_key();
    RegKey::predef(root)
        .open_subkey(&path)
        .and_then(|k| k.get_raw_value(name))
        .map(|v| v.bytes.first().map_or(true, |b| b & 1 == 0))
        .unwrap_or(true)
}

pub fn list_startup() -> Vec<StartupItem> {
    let mut out = Vec::new();
    let runs = [
        (HKEY_CURRENT_USER, RUN_KEY, StartupSource::UserRun),
        (HKEY_LOCAL_MACHINE, RUN_KEY, StartupSource::MachineRun),
        (HKEY_LOCAL_MACHINE, r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run", StartupSource::MachineRun32),
    ];
    for (root, path, source) in runs {
        if let Ok(key) = RegKey::predef(root).open_subkey(path) {
            for (name, value) in key.enum_values().flatten() {
                let command = value.to_string().trim_matches('"').to_string();
                let command = if value.vtype == REG_SZ || value.vtype == REG_EXPAND_SZ {
                    key.get_value::<String, _>(&name).unwrap_or(command)
                } else {
                    continue;
                };
                let enabled = approved_state(source, &name);
                let exe = exe_from_command(&command);
                let display = if name.trim().is_empty() {
                    exe.as_deref()
                        .and_then(|e| std::path::Path::new(e).file_stem())
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "(unnamed entry)".into())
                } else {
                    name.clone()
                };
                out.push(StartupItem { exe, name: display, value_name: name, command, source, enabled });
            }
        }
    }
    let folders = [
        (std::env::var("APPDATA").ok(), StartupSource::UserFolder),
        (std::env::var("ProgramData").ok(), StartupSource::CommonFolder),
    ];
    for (base, source) in folders {
        let Some(base) = base else { continue };
        let dir = std::path::Path::new(&base).join(r"Microsoft\Windows\Start Menu\Programs\Startup");
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let file = e.file_name().to_string_lossy().into_owned();
                if file.eq_ignore_ascii_case("desktop.ini") {
                    continue;
                }
                let full = e.path().to_string_lossy().into_owned();
                let enabled = approved_state(source, &file);
                let name = file.trim_end_matches(".lnk").to_string();
                out.push(StartupItem { name, value_name: file, command: full.clone(), exe: Some(full), source, enabled });
            }
        }
    }
    out
}

pub fn set_startup_enabled(item: &StartupItem, enabled: bool) -> Result<(), String> {
    let (root, path) = item.source.approved_key();
    let value_name = item.value_name.clone();
    let (key, _) = RegKey::predef(root).create_subkey(&path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            "This entry is for all users - turn on administrator mode in Settings to change it".to_string()
        } else {
            e.to_string()
        }
    })?;
    let mut bytes = vec![if enabled { 0x02 } else { 0x03 }, 0, 0, 0];
    let ft: u64 = if enabled {
        0
    } else {
        // FILETIME of "now": 100 ns ticks since 1601.
        let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() / 100).unwrap_or(0);
        (unix + 116_444_736_000_000_000) as u64
    };
    bytes.extend_from_slice(&ft.to_le_bytes());
    key.set_raw_value(&value_name, &RegValue { bytes: bytes.into(), vtype: REG_BINARY })
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                "This entry is for all users - turn on administrator mode in Settings to change it".to_string()
            } else {
                e.to_string()
            }
        })
}
