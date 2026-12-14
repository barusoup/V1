# Builds every Goose backend module as a shared library (DLL + import lib +
# C header) into native/build/. The Rust shell links these and calls the
# exported v1_* functions from the single backend thread that ran
# goose_init (Goose exports are not thread-safe across threads).
#
# Toolchain: the pinned Goose release under native/.tools (gitignored,
# fetched separately). Override with -GooseExe or $env:GOOSE_EXE.
param(
    [string]$GooseExe = $env:GOOSE_EXE,
    [string]$OutDir = (Join-Path $PSScriptRoot 'build')
)
$ErrorActionPreference = 'Stop'
if (-not $GooseExe) {
    $GooseExe = Join-Path $PSScriptRoot '.tools/goose/goose-v2026.6-windows-x64/goose.exe'
}
if (-not (Test-Path $GooseExe)) {
    throw "goose.exe not found at $GooseExe (run the download in native/README.md, or set GOOSE_EXE)"
}
New-Item -ItemType Directory -Force $OutDir | Out-Null

# module dir -> (source file, output dll stem)
$modules = @(
    @{ Dir = 'range';    Src = 'range.goose';    Out = 'v1range' },
    @{ Dir = 'pick';     Src = 'pick.goose';     Out = 'v1pick' },
    @{ Dir = 'theme';    Src = 'theme.goose';    Out = 'v1theme' },
    @{ Dir = 'spectrum'; Src = 'spectrum.goose'; Out = 'v1spectrum' },
    @{ Dir = 'playlist'; Src = 'playlist_c.goose'; Out = 'v1playlist' },
    @{ Dir = 'lyrics';   Src = 'lyrics_c.goose';   Out = 'v1lyrics' },
    @{ Dir = 'anim';     Src = 'anim_c.goose';     Out = 'v1anim' },
    @{ Dir = 'clock';    Src = 'clock_c.goose';    Out = 'v1clock' },
    @{ Dir = 'background'; Src = 'background_c.goose'; Out = 'v1background' },
    @{ Dir = 'prefs';    Src = 'prefs.goose';      Out = 'v1prefs' },
    @{ Dir = 'library';  Src = 'library_c.goose';  Out = 'v1library' },
    @{ Dir = 'backend';  Src = 'backend_c.goose';  Out = 'v1backend' }
)
foreach ($m in $modules) {
    $dir = Join-Path $PSScriptRoot "backend/$($m.Dir)"
    $src = Join-Path $dir $m.Src
    if (-not (Test-Path $src)) { Write-Host "skip $($m.Dir): no $src"; continue }
    Write-Host "== $($m.Out) from $src"
    Push-Location $dir
    try {
        # Goose warnings go to stderr; under $ErrorActionPreference=Stop
        # PowerShell would abort on them, so judge by exit code instead.
        $prevEAP = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        & $GooseExe build --shared --header "$($m.Out).h" $m.Src -o "$($m.Out).dll"
        $ec = $LASTEXITCODE
        $ErrorActionPreference = $prevEAP
        if ($ec -ne 0) { throw "goose build failed for $($m.Dir)" }
        foreach ($ext in 'dll', 'lib', 'h') {
            $f = Join-Path $dir "$($m.Out).$ext"
            if (Test-Path $f) { Copy-Item -Force $f $OutDir }
        }
    } finally { Pop-Location }
}
Write-Host "done: artifacts in $OutDir"
Get-ChildItem $OutDir | Select-Object Name, Length
