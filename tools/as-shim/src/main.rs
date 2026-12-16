// Minimal GNU `as` stand-in for dlltool: forwards to llvm-mc emitting COFF objects.
use std::process::{exit, Command};
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = None;
    let mut input = None;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "-o" { out = args.get(i + 1).cloned(); i += 2; continue; }
        if !a.starts_with('-') { input = Some(a.clone()); }
        i += 1;
    }
    let mc = std::env::var("LLVM_MC").ok().or_else(find_llvm_mc).unwrap_or_else(|| "llvm-mc.exe".into());
    let mut c = Command::new(mc);
    c.arg("-triple=x86_64-pc-windows-gnu").arg("-filetype=obj");
    if let Some(o) = out { c.arg("-o").arg(o); }
    if let Some(f) = input { c.arg(f); }
    exit(c.status().map(|s| s.code().unwrap_or(1)).unwrap_or(1));
}

/// Newest llvm-mc.exe shipped in the .NET Android SDK packs.
fn find_llvm_mc() -> Option<String> {
    let base = std::path::Path::new(r"C:\Program Files\dotnet\packs\Microsoft.Android.Sdk.Windows");
    let mut vers: Vec<_> = std::fs::read_dir(base).ok()?.flatten().map(|e| e.path()).collect();
    vers.sort();
    vers.iter().rev()
        .map(|v| v.join(r"tools\binutils\bin\llvm-mc.exe"))
        .find(|p| p.exists())
        .map(|p| p.to_string_lossy().into_owned())
}
