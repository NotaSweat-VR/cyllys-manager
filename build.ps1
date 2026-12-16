# Builds Cylly's Manager with the GNU Rust toolchain and copies the exe to dist\CyllysManager.exe.
# The GNU toolchain's dlltool needs an `as` assembler next to it. tools\as-shim is a tiny stand-in
# that forwards to llvm-mc from the .NET Android SDK; it is built and installed automatically.
# (With the MSVC toolchain and the Windows SDK, plain `cargo build --release` works instead.)
$tc = "$env:USERPROFILE\.rustup\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained"
$env:PATH = "$env:USERPROFILE\.cargo\bin;$tc;$env:PATH"
if ((Test-Path $tc) -and -not (Test-Path "$tc\as.exe")) {
    Push-Location "$PSScriptRoot\tools\as-shim"
    cmd /c "cargo build --release 2>&1"
    Pop-Location
    Copy-Item "$PSScriptRoot\tools\as-shim\target\release\as.exe" "$tc\as.exe"
}
Set-Location $PSScriptRoot
cmd /c "cargo build --release 2>&1"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
New-Item -ItemType Directory -Force "$PSScriptRoot\dist" | Out-Null
Copy-Item "$PSScriptRoot\target\release\cyllys-manager.exe" "$PSScriptRoot\dist\CyllysManager.exe" -Force
"Built: $PSScriptRoot\dist\CyllysManager.exe  ($([math]::Round((Get-Item "$PSScriptRoot\dist\CyllysManager.exe").Length / 1MB, 2)) MB)"
