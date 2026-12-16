# Cylly's Manager

A lightweight, good-looking replacement for Windows Task Manager, with a rounded, purple "liquid glass" window and colorful live graphs. You can rename it in Settings ("Jacob's Manager", anything you like).

Written in Rust with [egui](https://github.com/emilk/egui). One small exe, about **12–20 MB of RAM** and **~0.1% CPU** while open.

## Download

Grab `CyllysManager.exe` from the [latest release](../../releases/latest), put it in a folder where it will stay (for example `C:\Program Files\CyllysManager`), and run it.

> Put the exe in its permanent folder **before** the first run. Start-up, admin mode and the Task Manager replacement all point at the exe's location.

## What happens on first run

1. **One administrator prompt.** If you allow it, the app creates two Windows scheduled tasks (`CyllysManager` and `CyllysManager Logon`) set to *run with highest privileges*. From then on it always starts as administrator **without asking again**: when you open it, press Ctrl+Shift+Esc, or sign in. If you decline, it never asks again; you can turn it on later in **Settings → Administrator mode**.
2. **It replaces Task Manager.** Ctrl+Shift+Esc, the taskbar's "Task Manager" item and `taskmgr` open this app instead (through Windows' Image File Execution Options `Debugger` value). Turn it off in **Settings → Replace Windows Task Manager** to get the normal Task Manager back.
3. **It launches when you sign in** (minimized). Toggle in Settings.

## Features

**Everything Task Manager does**
- **Processes**: grouped into Apps / Background / Windows processes, with real app names and icons, expandable groups, and heat-colored CPU, memory, disk and GPU columns.
- **Performance**: live 60-second graphs for CPU (with a per-core view), memory (with a composition bar), every disk and its volumes, every network adapter, and each GPU.
- **Startup apps**: on/off switches for every app that starts at sign-in.
- **Users**, **Details** (every number for every process) and **Services** (start / stop / restart).

**Extras**
- Search everything (Ctrl+F); right-click menus everywhere.
- Suspend / resume, end a whole process tree, set priority, pin apps to the top, "Switch to" a window, restart Explorer, Run new task (Ctrl+N), "what's using the GPU".
- Rows never move under your cursor: the order pauses while something is selected or the mouse is over the list. End task re-checks the exact process right before ending it, so a reused process ID can never close the wrong program.
- Warns before ending a process that would crash Windows.
- Always-on-top pin, live CPU/memory/disk/GPU meters in the sidebar.
- Six accent themes, glass-tint slider, update speed, editable app name.

## Safe with anti-cheat games

The process list comes from one `NtQuerySystemInformation` call, the same source Windows' own Task Manager uses. It doesn't open any process to list it and never reads another program's memory. A process handle is opened only when you act (end task, priority, suspend), with just the right needed for that action.

## Uninstall

1. In Settings, turn off **Replace Windows Task Manager** and **Launch when Windows starts**.
2. Remove the admin-mode tasks from an administrator PowerShell:
   ```powershell
   schtasks /delete /tn "CyllysManager" /f; schtasks /delete /tn "CyllysManager Logon" /f
   ```
3. Delete the exe and `%APPDATA%\CyllysManager`.

## Building from source

With a normal Rust install (MSVC toolchain + Visual Studio Build Tools with the Windows SDK):

```powershell
cargo build --release
```

The exe is `target\release\cyllys-manager.exe`.

`build.ps1` builds with the **GNU** toolchain instead (no Windows SDK needed) and copies the result to `dist\CyllysManager.exe`. That toolchain's `dlltool` needs a GNU assembler; `tools\as-shim` is a tiny stand-in that forwards to `llvm-mc` (found in the .NET Android SDK workload). The script builds it automatically.

### Project layout

| File | What it does |
| --- | --- |
| `src/main.rs` | Entry point, single instance, admin hand-off |
| `src/app.rs` | Window chrome, navigation, dialogs, actions |
| `src/pages/` | One file per page |
| `src/collector.rs` | Background sampler (runs off the UI thread) |
| `src/win.rs` | Win32: processes, icons, glass, services, registry |
| `src/admin.rs` | "Ask for admin once" scheduled tasks |
| `src/theme.rs`, `src/widgets.rs` | Colors, glass painting, custom widgets |

## License

MIT
