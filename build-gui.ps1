# Build native GUI exe with manual MSVC env
Set-Location 'E:/netwatch'
$sdk = Join-Path (Get-Location) 'npcap-sdk'
$libx64 = Join-Path $sdk 'Lib\x64'
$env:NPCAP_SDK = $sdk
$msvc = 'C:/Program Files\Microsoft Visual Studio\2022\Community\VC\Tools\MSVC\14.40.33807'
$wkit = 'C:/Program Files (x86)\Windows Kits\10'
$wkitVer = '10.0.19041.0'
$env:PATH = "$msvc\bin\Hostx64\x64;$wkit\bin\$wkitVer\x64;$env:PATH"
$env:INCLUDE = "$msvc\include;$wkit\Include\$wkitVer\ucrt;$wkit\Include\$wkitVer\um;$wkit\Include\$wkitVer\shared;$wkit\Include\$wkitVer\winrt;$wkit\Include\$wkitVer\cppwinrt"
$env:LIB = "$msvc\lib\x64;$wkit\Lib\$wkitVer\ucrt\x64;$wkit\Lib\$wkitVer\um\x64;$libx64"
# 尝试静态链接 CRT，减少 VC++ 运行库依赖（delayimp.lib 等外部静态库仍可能引入 VCRUNTIME140）。
$env:RUSTFLAGS = (($env:RUSTFLAGS, '-C target-feature=+crt-static' | Where-Object { $_ }) -join ' ')
cargo build --release --target x86_64-pc-windows-msvc --features gui --bin netwatch-gui 2>&1 | Tee-Object -FilePath 'E:/netwatch/build-gui.log'
Write-Output "GUI_BUILD_EXIT=$LASTEXITCODE"
