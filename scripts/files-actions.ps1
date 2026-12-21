<#
.SYNOPSIS
    Lists the actions of Files as rows of docs/feature-parity.md.

.DESCRIPTION
    Reads every `*Action.cs` under `src/Files.App/Actions/` of a Files checkout (abstract `Base*` classes and the `I*` interfaces left out),
    takes its category (the folder), class name, label, description and shortcut, and prints one Markdown table row
    per action with the status `open`. Labels and descriptions are looked up in Files' English resources
    (`src/Files.App/Strings/en-US/Resources.resw`); where an action builds its label at run time, the resource key
    is shown instead.

.EXAMPLE
    pwsh -File scripts/files-actions.ps1 -FilesRoot C:\src\Files > rows.md
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $FilesRoot
)

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$FilesRoot = (Resolve-Path $FilesRoot).Path.TrimEnd('\')
$actions = Join-Path $FilesRoot 'src\Files.App\Actions'
$resw = Join-Path $FilesRoot 'src\Files.App\Strings\en-US\Resources.resw'
if (-not (Test-Path $actions)) { throw "$actions not found: is $FilesRoot a Files checkout?" }

$strings = @{}
foreach ($entry in ([xml](Get-Content -Raw -Encoding utf8 $resw)).root.data) {
    $strings[$entry.name] = $entry.value
}

# `Strings.Foo_Bar` names the resource `Foo.Bar` (or `Foo_Bar`).
function Resolve-String([string] $source, [string] $property) {
    $pattern = "\b$property\s*=>\s*(?:\r?\n\s*)?Strings\.(\w+)\.GetLocalizedResource"
    $found = [regex]::Match($source, $pattern)
    if (-not $found.Success) { return '' }
    $key = $found.Groups[1].Value
    foreach ($candidate in $key, ($key -replace '_(?=[^_]*$)', '.')) {
        if ($strings.ContainsKey($candidate)) { return $strings[$candidate] }
    }
    $key
}

function Resolve-HotKey([string] $source) {
    $found = [regex]::Match($source, '\bHotKey\s*=>\s*(?:\r?\n\s*)?new\(\s*Keys\.(\w+)(?:\s*,\s*KeyModifiers\.(\w+))?')
    if (-not $found.Success) { return '' }
    $modifiers = $found.Groups[2].Value -creplace '(?<=[a-z])(?=[A-Z])', '+'
    if ($modifiers) { "$modifiers+$($found.Groups[1].Value)" } else { $found.Groups[1].Value }
}

$files = Get-ChildItem -Recurse -Path $actions -Filter '*Action.cs' | Where-Object { $_.BaseName -notlike 'Base*' -and $_.BaseName -cnotmatch '^I[A-Z]' } |
    Sort-Object { $_.Directory.Name }, BaseName
foreach ($file in $files) {
    $source = Get-Content -Raw -Encoding utf8 $file.FullName
    if ($source -match '\babstract\s+(partial\s+)?class\b') { continue }
    $category = $file.Directory.FullName.Substring($actions.Length).Trim('\')
    $label = Resolve-String $source 'Label'
    $description = Resolve-String $source 'Description'
    $hotKey = Resolve-HotKey $source
    $note = (@($label, $description, $hotKey) | Where-Object { $_ }) -join ' · '
    "| $($file.BaseName) | $category | | open | $($note -replace '\|', '\|') |"
}
