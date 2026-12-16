# Builds the release files in dist\: the setup file, the zip of the programs and
# the browser extension, each with a SHA-256 file and a signature.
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

$env:LINKROUTER_SETUP_ZIP = $null
cargo build --release --workspace --locked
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

# The setup file carries the zip, so it installs exactly the same files.
$env:LINKROUTER_SETUP_ZIP = $zip
cargo build --release --locked -p linkrouter-setup
if ($LASTEXITCODE -ne 0) { throw 'The setup build failed.' }
$env:LINKROUTER_SETUP_ZIP = $null
$setup = Join-Path $dist "$name-setup.exe"
Copy-Item target\release\linkrouter-setup.exe $setup -Force

# The extension on its own, for loading it in Brave, Chrome or Edge without installing anything else.
$extension = Join-Path $dist "$name-browser-extension.zip"
if (Test-Path $extension) { Remove-Item -Force $extension }
Compress-Archive -Path extension\* -DestinationPath $extension

foreach ($file in $setup, $zip, $extension) {
    $hash = (Get-FileHash -Algorithm SHA256 $file).Hash.ToLower()
    $leaf = Split-Path -Leaf $file
    [IO.File]::WriteAllText("$file.sha256", "$hash  $leaf`n")
    & target\release\linkrouter-sign.exe sign $file
    if ($LASTEXITCODE -ne 0) { throw 'Signing failed. Is the signing key in place?' }
    '{0,8:N0} KB  {1}' -f ((Get-Item $file).Length / 1KB), $leaf
}
