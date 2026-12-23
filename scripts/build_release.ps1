$ErrorActionPreference = "Stop"
$env:PATH = "$env:USERPROFILE\.cargo\bin;" + $env:PATH

Write-Host "Building Tinycast Windows release binary..."
cargo build --release --workspace
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$exe = Join-Path $PSScriptRoot "..\target\release\tinycast.exe"
if (-not (Test-Path $exe)) {
    throw "Release binary missing at $exe"
}

$dist = Join-Path $PSScriptRoot "..\dist"
New-Item -ItemType Directory -Force -Path $dist | Out-Null
Copy-Item -Force $exe (Join-Path $dist "tinycast.exe")

$zipPath = Join-Path $dist "tinycast-windows-x86_64.zip"
if (Test-Path $zipPath) { Remove-Item -Force $zipPath }
Add-Type -AssemblyName System.IO.Compression.FileSystem
$staging = Join-Path $dist "pkg"
if (Test-Path $staging) { Remove-Item -Recurse -Force $staging }
New-Item -ItemType Directory -Force -Path $staging | Out-Null
Copy-Item -Force $exe (Join-Path $staging "tinycast.exe")
Copy-Item -Force (Join-Path $PSScriptRoot "..\README.md") (Join-Path $staging "README.md")
[System.IO.Compression.ZipFile]::CreateFromDirectory($staging, $zipPath)

Write-Host "Packaged portable release: $zipPath"
