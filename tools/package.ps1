# Builds the release zip, its SHA-256 file and its signature in dist\.
#
#   powershell -File tools\package.ps1
#
# Signing needs the project key (see tools/sign). `linkrouter update` installs
# a release only if its signature matches.

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(\d+)\.(\d+)\.\d+"').Matches[0]
$short = "$($version.Groups[1].Value).$($version.Groups[2].Value)"
$name = "LinkRouter-$short"

cargo build --release --workspace
if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }

$dist = Join-Path $root 'dist'
$stage = Join-Path $dist $name
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null

$programs = 'linkrouter.exe', 'linkrouter-engine.exe', 'linkrouter-handler.exe', 'linkrouter-settings.exe', 'linkrouter-native-host.exe'
foreach ($p in $programs) { Copy-Item "target\release\$p" $stage }
Copy-Item -Recurse extension (Join-Path $stage 'extension')
New-Item -ItemType Directory -Force (Join-Path $stage 'docs') | Out-Null
Copy-Item docs\*.md (Join-Path $stage 'docs')
foreach ($f in 'README.md', 'LICENSE', 'NOTICE') {
    if (Test-Path $f) { Copy-Item $f $stage }
}
if (Test-Path licenses) { Copy-Item -Recurse licenses (Join-Path $stage 'licenses') }

$zip = Join-Path $dist "$name-windows-x64.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path $stage -DestinationPath $zip
Remove-Item -Recurse -Force $stage

$hash = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLower()
$leaf = Split-Path -Leaf $zip
[IO.File]::WriteAllText("$zip.sha256", "$hash  $leaf`n")

& target\release\linkrouter-sign.exe sign $zip
if ($LASTEXITCODE -ne 0) { throw 'Signing failed. Is the signing key in place?' }

Write-Host "Built $leaf"
Write-Host "SHA-256 $hash"
