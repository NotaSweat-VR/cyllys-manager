//! "Ask for admin once": two scheduled tasks that run Cylly's Manager with highest privileges.
//!
//! * `CyllysManager`       – started on demand; every normal launch (and Ctrl+Shift+Esc through
//!                           the Task Manager hook) hands off to it, so the app is elevated
//!                           without a UAC prompt.
//! * `CyllysManager Logon` – the same, triggered when you sign in (replaces the Run key).
//!
//! Creating them needs administrator rights once; running them never does.

use std::os::windows::process::CommandExt;
use std::process::Command;

pub const TASK: &str = "CyllysManager";
pub const LOGON_TASK: &str = "CyllysManager Logon";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn schtasks(args: &[&str]) -> Option<(bool, String)> {
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let out = Command::new(format!("{}\\System32\\schtasks.exe", sys))
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    Some((out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned()))
}

fn exe() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// True when the on-demand task exists and points at this exe (not an old copy elsewhere).
pub fn installed() -> bool {
    match schtasks(&["/query", "/tn", TASK, "/xml", "ONE"]) {
        Some((true, xml)) => xml.to_lowercase().contains(&xml_escape(&exe()).to_lowercase()),
        _ => false,
    }
}

/// Starts the elevated copy through the task. Returns false if that didn't work.
pub fn run_task(at_startup: bool) -> bool {
    let name = if at_startup { LOGON_TASK } else { TASK };
    matches!(schtasks(&["/run", "/tn", name]), Some((true, _)))
}

fn task_xml(args: &str, logon: bool) -> String {
    let user = format!(
        "{}\\{}",
        std::env::var("USERDOMAIN").unwrap_or_default(),
        std::env::var("USERNAME").unwrap_or_default()
    );
    let user = xml_escape(&user);
    let trigger = if logon {
        format!("<LogonTrigger><Enabled>true</Enabled><UserId>{}</UserId><Delay>PT3S</Delay></LogonTrigger>", user)
    } else {
        String::new()
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Starts Cylly's Manager with administrator rights, without a prompt.</Description></RegistrationInfo>
  <Triggers>{trigger}</Triggers>
  <Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <AllowHardTerminate>true</AllowHardTerminate>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{exe}</Command><Arguments>{args}</Arguments></Exec></Actions>
</Task>"#,
        trigger = trigger,
        user = user,
        exe = xml_escape(&exe()),
        args = args,
    )
}

fn create(name: &str, xml: &str) -> Result<(), String> {
    let path = std::env::temp_dir().join(format!("cylly-task-{}.xml", std::process::id()));
    let mut bytes = vec![0xFF, 0xFE];
    for u in xml.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let p = path.to_string_lossy().into_owned();
    let r = schtasks(&["/create", "/tn", name, "/xml", &p, "/f"]);
    let _ = std::fs::remove_file(&path);
    match r {
        Some((true, _)) => Ok(()),
        _ => Err(format!("Couldn't create the scheduled task \"{}\"", name)),
    }
}

/// Creates both tasks. Must run elevated.
pub fn install(start_with_windows: bool) -> Result<(), String> {
    create(TASK, &task_xml("--elevated", false))?;
    create(LOGON_TASK, &task_xml("--startup --elevated", true))?;
    set_logon_enabled(start_with_windows)
}

pub fn set_logon_enabled(on: bool) -> Result<(), String> {
    match schtasks(&["/change", "/tn", LOGON_TASK, if on { "/enable" } else { "/disable" }]) {
        Some((true, _)) => Ok(()),
        _ => Err("Couldn't change the sign-in task (needs admin mode)".into()),
    }
}

pub fn logon_task_exists() -> bool {
    matches!(schtasks(&["/query", "/tn", LOGON_TASK]), Some((true, _)))
}
