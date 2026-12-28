# Dot-source only in the build/run shell. Never writes machine or user settings.
$Root = Split-Path -Parent $PSScriptRoot
$Tools = Join-Path $Root '.tools'
$Artifacts = if ($env:CARGO_TARGET_DIR) { [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR) } else { Join-Path $Root 'target' }
$Media = "$Tools\gst-new\app"
$env:LIBCLANG_PATH = "$Tools\llvm\bin"
$env:PATH = "$Media\bin;$Tools\bin;$env:LIBCLANG_PATH;$env:PATH"
$env:PKG_CONFIG = "$Media\bin\pkg-config.exe"
$env:PKG_CONFIG_PATH = "$Media\lib\pkgconfig"
$env:GSTREAMER_1_0_ROOT_MSVC_X86_64 = "$Media\"
$env:GST_PLUGIN_SYSTEM_PATH_1_0 = "$Media\lib\gstreamer-1.0"
$env:GST_PLUGIN_SCANNER_1_0 = "$Media\libexec\gstreamer-1.0\gst-plugin-scanner.exe"
$env:GST_REGISTRY_1_0 = "$Tools\reg128.bin"
$env:PYTHONUTF8 = 1
if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = 3 }
if (-not (Test-Path -LiteralPath $env:PKG_CONFIG)) {throw 'Execute scripts\preparar.ps1 primeiro.'}
