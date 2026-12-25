<#
.SYNOPSIS
  Download the eSpeak NG data espeak-ng-rs reads (Windows; also runs on PowerShell 7 elsewhere).

.EXAMPLE
  irm https://github.com/eugenehp/espeak-ng-rs/releases/latest/download/get-espeak-ng-data.ps1 | iex

.EXAMPLE
  .\get-espeak-ng-data.ps1 -Lang en,de -Version v0.4.0 -Dest .\espeak-ng-data

.DESCRIPTION
  -Lang     dictionaries to fetch (en, de, cmn, ...); default all
  -Version  release tag, e.g. v0.4.0; default the latest release
  -Dest     where to put the data; default %LOCALAPPDATA%\espeak-ng-data, which espeak-ng-rs searches
  -Repo     default eugenehp/espeak-ng-rs
  -BaseUrl  fetch from here instead of GitHub (a mirror, or a local directory)

  Every file is checked against the release's SHA256SUMS.
#>
param(
    [string[]]$Lang = @(),
    [string]$Version = 'latest',
    [string]$Dest = $(if ($env:LOCALAPPDATA) { Join-Path $env:LOCALAPPDATA 'espeak-ng-data' }
                      else { Join-Path $HOME '.local/share/espeak-ng-data' }),
    [string]$Repo = 'eugenehp/espeak-ng-rs',
    [string]$BaseUrl = ''
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

if (-not $BaseUrl) {
    $BaseUrl = if ($Version -eq 'latest') { "https://github.com/$Repo/releases/latest/download" }
               else { "https://github.com/$Repo/releases/download/$Version" }
}
$Lang = @($Lang | ForEach-Object { $_ -split ',' } | Where-Object { $_ })

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("espeak-ng-data-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null

function Fetch([string]$name) {
    $out = Join-Path $tmp $name
    if (Test-Path -LiteralPath $BaseUrl) { Copy-Item (Join-Path $BaseUrl $name) $out }
    else { Invoke-WebRequest -UseBasicParsing -Uri "$BaseUrl/$name" -OutFile $out }
    $out
}

try {
    $sums = @{}
    foreach ($line in Get-Content (Fetch 'SHA256SUMS')) {
        $hash, $file = $line -split '\s+\*?', 2
        if ($file) { $sums[$file] = $hash.ToLowerInvariant() }
    }

    function Get-Verified([string]$name) {
        if (-not $sums.ContainsKey($name)) { throw "$name is not in this release" }
        $path = Fetch $name
        if ((Get-FileHash -Algorithm SHA256 $path).Hash.ToLowerInvariant() -ne $sums[$name]) {
            throw "checksum mismatch for $name"
        }
        $path
    }

    $archive = if ($Lang.Count -eq 0) { 'espeak-ng-data.zip' } else { 'espeak-ng-data-core.zip' }
    Expand-Archive -Path (Get-Verified $archive) -DestinationPath $tmp -Force
    foreach ($l in $Lang) {
        Copy-Item (Get-Verified "${l}_dict") (Join-Path $tmp 'espeak-ng-data')
    }

    New-Item -ItemType Directory -Force -Path $Dest | Out-Null
    Copy-Item -Recurse -Force (Join-Path $tmp 'espeak-ng-data/*') $Dest
    Write-Host "eSpeak NG data installed in $Dest"
}
finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
