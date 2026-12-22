#Requires -Version 7
<#
.SYNOPSIS
    Measures GFiles against Glint on this PC: start to the first folder, opening a big folder, and scrolling it.

.DESCRIPTION
    Builds both apps with the `profiling` profile (the build scripts/bench.mjs measures Glint with), makes a folder
    of empty files if it is missing, and runs the two apps one after the other, never at once, each with a profile
    of its own (APPDATA and LOCALAPPDATA point into the scratch folder, as bench.mjs does), so the Glint installed on
    this PC is never touched. Prints a table: each measure's median and p95 for both, and how far GFiles is off.

    Start with the info pane: Glint's preview pane is on until it is switched off, GFiles' info pane is off until it is
    switched on. So GFiles is started a third time in each round, with a profile that has it on.

    Start: GLINT_BENCH_START, the time from process creation to the first folder painted (C:\Windows\System32 by
    default). Each app is launched once before it is measured, and the first measured launch is shown apart; a real
    cold start needs a reboot first.
    Window: GLINT_FRAME_STATS during Glint's measured run (GLINT_SELFTEST=bench:<folder>) and GFiles'
    (--bench-scroll <folder>), which share the steps `open` and `scroll`.

.EXAMPLE
    pwsh -File scripts/compare.ps1 -Runs 10
#>
[CmdletBinding()]
param(
    [int] $Runs = 10,
    [int] $WindowRuns = 0,
    # Glint's measured run does far more than scroll and takes minutes: fewer of them, 3 by default.
    [int] $GlintWindowRuns = 3,
    [string] $Folder = (Join-Path $env:TEMP 'fg-bench\100k'),
    [int] $Files = 100000,
    [string] $StartFolder = 'C:\Windows\System32',
    [switch] $SkipBuild,
    [switch] $StartsOnly
)

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
if ($WindowRuns -le 0) { $WindowRuns = $Runs }
if ($StartsOnly) { $WindowRuns = 0 }
$GlintWindowRuns = [math]::Min($GlintWindowRuns, $WindowRuns)
$root = Split-Path -Parent $PSScriptRoot
$scratch = Join-Path $env:TEMP 'fg-bench\runs'
$exes = [ordered]@{
    'Glint'  = Join-Path $root 'target\ui\profiling\Glint.exe'
    'GFiles' = Join-Path $root 'target\ui\profiling\GFiles.exe'
}
$windowMeasures = @(
    'open: draw', 'open: input to frame', 'scroll: draw', 'scroll: input to frame', 'scroll: present',
    'change view: draw', 'grid scroll: draw', 'grid scroll: present', 'grid zoom: draw'
)

function Invoke-Build {
    Write-Host 'Baue Glint und GFiles im Profil "profiling" ...'
    Push-Location $root
    try {
        cargo build --profile profiling --locked -p glint -p fg-app
        if ($LASTEXITCODE -ne 0) { throw "cargo build endete mit $LASTEXITCODE." }
    } finally { Pop-Location }
}

function New-BenchFolder([string] $path, [int] $count) {
    $have = if (Test-Path $path) { [System.IO.Directory]::GetFiles($path).Length } else { 0 }
    if ($have -ge $count) { return }
    Write-Host "Lege $count leere Dateien in $path an ..."
    [void][System.IO.Directory]::CreateDirectory($path)
    for ($i = $have; $i -lt $count; $i++) {
        [System.IO.File]::Create((Join-Path $path ('file {0:D6}.txt' -f $i))).Dispose()
    }
}

# A profile of the app's own: its folders under the scratch folder, light theme, English, the window where
# bench.mjs puts Glint's.
function New-Profile([string] $app) {
    $home_ = Join-Path $scratch "profile-$app"
    if (Test-Path $home_) { Remove-Item -Recurse -Force $home_ -Confirm:$false }
    $roaming = Join-Path $home_ 'Roaming'
    $local = Join-Path $home_ 'Local'
    $temp = Join-Path $home_ 'Temp'
    [void][System.IO.Directory]::CreateDirectory($roaming)
    [void][System.IO.Directory]::CreateDirectory($temp)
    $glintLocal = Join-Path $local 'com.shado.shadui-ripgrep'
    [void][System.IO.Directory]::CreateDirectory($glintLocal)
    '{"left":80,"top":60,"right":1680,"bottom":1060,"maximized":false}' |
        Set-Content -Encoding utf8NoBOM (Join-Path $glintLocal 'window.json')
    @{ APPDATA = $roaming; LOCALAPPDATA = $local; TEMP = $temp; TMP = $temp; GLINT_THEME = 'light'; GLINT_LANGUAGE = 'en' }
}

# Runs `exe` with `arguments` and the environment `env` until it ends; throws when it takes longer than `most`
# seconds or ends with an error.
function Invoke-App([string] $exe, [string[]] $arguments, [hashtable] $env, [int] $most, [string] $what) {
    $info = [System.Diagnostics.ProcessStartInfo]::new($exe)
    foreach ($argument in $arguments) { $info.ArgumentList.Add($argument) }
    $info.UseShellExecute = $false
    foreach ($name in 'GLINT_FRAME_LOG', 'GLINT_FRAME_STATS', 'GLINT_BENCH_START', 'GLINT_SELFTEST') {
        [void]$info.Environment.Remove($name)
    }
    foreach ($pair in $env.GetEnumerator()) { $info.Environment[$pair.Key] = $pair.Value }
    $process = [System.Diagnostics.Process]::Start($info)
    if (-not $process.WaitForExit($most * 1000)) {
        $process.Kill($true)
        throw "$what endete nicht binnen $most s."
    }
    if ($process.ExitCode -ne 0) { throw "$what endete mit Exit-Code $($process.ExitCode)." }
}

function Get-Median([double[]] $values) {
    if ($values.Count -eq 0) { return [double]::NaN }
    $sorted = @($values | Sort-Object)
    $half = [int][math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2) { $sorted[$half] } else { ($sorted[$half - 1] + $sorted[$half]) / 2 }
}

function Get-P95([double[]] $values) {
    if ($values.Count -eq 0) { return [double]::NaN }
    $sorted = @($values | Sort-Object)
    $sorted[[int][math]::Ceiling($sorted.Count * 95 / 100) - 1]
}

function Measure-Start([string] $app, [hashtable] $env) {
    $file = Join-Path $scratch "start-$app.txt"
    if (Test-Path $file) { Remove-Item $file -Confirm:$false }
    $arguments = if ($app -eq 'GFiles') { @($StartFolder) } else { @() }
    Invoke-App $exes[$app] $arguments ($env + @{ GLINT_BENCH_START = $file }) 30 "$app (Start)"
    if (-not (Test-Path $file)) { throw "$app hat keine Startzeit geschrieben." }
    [double]::Parse((Get-Content $file -TotalCount 1).Trim(), [System.Globalization.CultureInfo]::InvariantCulture)
}

function Measure-Window([string] $app, [hashtable] $env, [int] $run) {
    $file = Join-Path $scratch "window-$app-$run.json"
    if (Test-Path $file) { Remove-Item $file -Confirm:$false }
    if ($app -eq 'Glint') {
        Invoke-App $exes[$app] @() ($env + @{ GLINT_SELFTEST = "bench:$Folder"; GLINT_FRAME_STATS = $file }) 600 'Glint (Messlauf)'
    } else {
        Invoke-App $exes[$app] @('--bench-scroll', $Folder) ($env + @{ GLINT_FRAME_STATS = $file }) 600 'GFiles (Messlauf)'
    }
    if (-not (Test-Path $file)) { throw "$app hat keine Messwerte geschrieben." }
    (Get-Content $file -Raw | ConvertFrom-Json).measures
}

function Format-Ms([double] $ms) {
    if ([double]::IsNaN($ms)) { return '-' }
    $ms.ToString('0.00', [System.Globalization.CultureInfo]::GetCultureInfo('de-DE'))
}

function Format-Off([double] $glint, [double] $ours) {
    if ([double]::IsNaN($glint) -or [double]::IsNaN($ours) -or $glint -eq 0) { return '-' }
    $off = ($ours - $glint) / $glint * 100
    $off.ToString('+0.0;-0.0;0.0', [System.Globalization.CultureInfo]::GetCultureInfo('de-DE')) + ' %'
}

if (-not $SkipBuild) { Invoke-Build }
# Both of the code as it is now: an exe older than the last change to it would be measured against another version.
$changed = [datetimeoffset](git -C $root log -1 --format=%cI -- crates vendor Cargo.lock)
foreach ($app in $exes.Keys) {
    if (-not (Test-Path $exes[$app])) { throw "$($exes[$app]) fehlt. Ohne -SkipBuild bauen." }
    if ($SkipBuild -and (Get-Item $exes[$app]).LastWriteTime -lt $changed.LocalDateTime) {
        throw "$($exes[$app]) ist älter als die letzte Änderung am Code. Ohne -SkipBuild bauen."
    }
}
[void][System.IO.Directory]::CreateDirectory($scratch)
New-BenchFolder $Folder $Files

$profiles = @{}
foreach ($app in $exes.Keys) { $profiles[$app] = New-Profile $app }
$profiles['GFiles, Infobereich'] = New-Profile 'GFiles-Info'
# One launch of each before the measured ones, so neither app's first measured start is the first start of its
# exe (Windows reading and scanning a new file). For Glint it also makes the start folder its last session's.
Invoke-App $exes['Glint'] @() ($profiles['Glint'] + @{ GLINT_SELFTEST = "fly:$StartFolder|wait,quit" }) 60 'Glint (Vorlauf)'
[void](Measure-Start 'GFiles' $profiles['GFiles'])
[void](Measure-Start 'GFiles' $profiles['GFiles, Infobereich'])
$state = Join-Path $profiles['GFiles, Infobereich'].APPDATA 'dev.musiker15.gfiles\state.json'
$kept = Get-Content $state -Raw
if (-not $kept.Contains('"showPreviewPane":false')) { throw "$state hat keinen Schalter für den Infobereich." }
$kept.Replace('"showPreviewPane":false', '"showPreviewPane":true') | Set-Content -Encoding utf8NoBOM -NoNewline $state

$starts = @{}
foreach ($name in $profiles.Keys) { $starts[$name] = [System.Collections.Generic.List[double]]::new() }
for ($run = 1; $run -le $Runs; $run++) {
    foreach ($name in 'Glint', 'GFiles', 'GFiles, Infobereich') {
        Write-Host "Start ${run}/${Runs}: $name"
        $app = if ($name -eq 'Glint') { 'Glint' } else { 'GFiles' }
        # One failed run costs its own number, not the ones before it.
        try { $starts[$name].Add((Measure-Start $app $profiles[$name])) } catch { Write-Warning $_ }
        Start-Sleep -Milliseconds 500
    }
}

$window = @{ 'Glint' = @{}; 'GFiles' = @{} }
for ($run = 1; $run -le $WindowRuns; $run++) {
    foreach ($app in $exes.Keys) {
        if ($app -eq 'Glint' -and $run -gt $GlintWindowRuns) { continue }
        Write-Host "Messlauf ${run}/${WindowRuns}: $app"
        $measures = try { Measure-Window $app $profiles[$app] $run } catch { Write-Warning $_; @() }
        foreach ($measure in $measures) {
            if ($windowMeasures -notcontains $measure.name) { continue }
            if (-not $window[$app].ContainsKey($measure.name)) {
                $window[$app][$measure.name] = @{ median = [System.Collections.Generic.List[double]]::new(); p95 = [System.Collections.Generic.List[double]]::new() }
            }
            $window[$app][$measure.name].median.Add([double]$measure.medianMs)
            $window[$app][$measure.name].p95.Add([double]$measure.p95Ms)
        }
    }
}

$rows = [System.Collections.Generic.List[object]]::new()
function Add-Row([string] $name, [double] $gm, [double] $gp, [double] $fm, [double] $fp) {
    $rows.Add([pscustomobject]@{
        'Messgröße'       = $name
        'Glint Median'    = Format-Ms $gm
        'Glint p95'       = Format-Ms $gp
        'GFiles Median'   = Format-Ms $fm
        'GFiles p95'      = Format-Ms $fp
        'Abweichung'      = Format-Off $gm $fm
    })
}
$warmGlint = [double[]]($starts['Glint'] | Select-Object -Skip 1)
$warmOurs = [double[]]($starts['GFiles'] | Select-Object -Skip 1)
$warmInfo = [double[]]($starts['GFiles, Infobereich'] | Select-Object -Skip 1)
Add-Row 'Start, erster gemessener Lauf (ms)' $starts['Glint'][0] ([double]::NaN) $starts['GFiles'][0] ([double]::NaN)
Add-Row "Start, warm ($($Runs - 1) Läufe, ms)" (Get-Median $warmGlint) (Get-P95 $warmGlint) (Get-Median $warmOurs) (Get-P95 $warmOurs)
Add-Row "Start, warm, mit Infobereich" (Get-Median $warmGlint) (Get-P95 $warmGlint) (Get-Median $warmInfo) (Get-P95 $warmInfo)
foreach ($name in $windowMeasures) {
    $g = $window['Glint'][$name]
    $f = $window['GFiles'][$name]
    if (-not $g -and -not $f) { continue }
    $gm = if ($g) { Get-Median ([double[]]$g.median) } else { [double]::NaN }
    $gp = if ($g) { Get-Median ([double[]]$g.p95) } else { [double]::NaN }
    $fm = if ($f) { Get-Median ([double[]]$f.median) } else { [double]::NaN }
    $fp = if ($f) { Get-Median ([double[]]$f.p95) } else { [double]::NaN }
    Add-Row "$name (ms je Bild)" $gm $gp $fm $fp
}

Write-Host ''
Write-Host "Ordner: $Folder ($Files Dateien), Start in $StartFolder, $Runs Starts je App, $WindowRuns Messläufe GFiles, $GlintWindowRuns Glint."
$rows | Format-Table -AutoSize | Out-String -Width 200 | Write-Host
$out = Join-Path $scratch 'compare.json'
@{ table = $rows; startsMs = $starts } | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8NoBOM $out
Write-Host "Gespeichert in $out."
