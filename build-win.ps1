# netwatch Windows build script - manual MSVC env (no DevShell, no reg.exe)
# Run: powershell -NoProfile -ExecutionPolicy Bypass -File E:\netwatch\build-win.ps1
$ErrorActionPreference = 'Stop'
Set-Location 'E:\netwatch'

# --- Npcap SDK (already downloaded & verified) ---
$sdk = Join-Path (Get-Location) 'npcap-sdk'
$libx64 = Join-Path $sdk 'Lib\x64'
if (-not (Test-Path (Join-Path $libx64 'wpcap.lib'))) {
    Write-Output 'Downloading Npcap SDK ...'
    $zip = 'npcap-sdk.zip'
    if (-not (Test-Path $zip)) {
        Invoke-WebRequest -Uri 'https://npcap.com/dist/npcap-sdk-1.13.zip' -OutFile $zip
    }
    $got = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    $want = 'dad1f2bf1b02b787be08ca4862f99e39a876c1f274bac4ac0cedc9bbc58f94fd'
    if ($got -ne $want) { throw "Npcap SDK SHA256 mismatch: $got != $want" }
    Expand-Archive -Path $zip -DestinationPath $sdk -Force
}
$env:NPCAP_SDK = $sdk

# --- Manual MSVC environment (bypass DevShell which invokes reg.exe) ---
$msvc = 'C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Tools\MSVC\14.40.33807'
$wkit = 'C:\Program Files (x86)\Windows Kits\10'
$wkitVer = '10.0.19041.0'

$env:PATH = "$msvc\bin\Hostx64\x64;$wkit\bin\$wkitVer\x64;$env:PATH"
$env:INCLUDE = "$msvc\include;$wkit\Include\$wkitVer\ucrt;$wkit\Include\$wkitVer\um;$wkit\Include\$wkitVer\shared;$wkit\Include\$wkitVer\winrt;$wkit\Include\$wkitVer\cppwinrt"
$env:LIB = "$msvc\lib\x64;$wkit\Lib\$wkitVer\ucrt\x64;$wkit\Lib\$wkitVer\um\x64;$libx64"
# 尝试静态链接 CRT，减少 VC++ 运行库依赖（delayimp.lib 等外部静态库仍可能引入 VCRUNTIME140）。
$env:RUSTFLAGS = (($env:RUSTFLAGS, '-C target-feature=+crt-static' | Where-Object { $_ }) -join ' ')

Write-Output '--- toolchain check ---'
Write-Output ((Get-Command cargo).Source)
Write-Output ((Get-Command cl).Source)
Write-Output ("LIB set: " + [bool]$env:LIB)
Write-Output '--- build start ---'

cargo build --release --target x86_64-pc-windows-msvc
if ($LASTEXITCODE -eq 0) {
    Write-Output "BUILD_OK: E:\netwatch\target\x86_64-pc-windows-msvc\release\netwatch.exe"
} else {
    Write-Output "BUILD_FAILED: exit code $LASTEXITCODE"
}
exit $LASTEXITCODE
