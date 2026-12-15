# Opens a Spotify Jam invite in the Spotify desktop app.
# Usage:  .\tools\test-jam-link.ps1 "https://spotify.link/..."          resolve and open
#         .\tools\test-jam-link.ps1 "https://spotify.link/..." -DryRun  resolve only
param(
    [Parameter(Mandatory = $true)][string]$Url,
    [switch]$DryRun
)

$ErrorActionPreference = 'Stop'
$allowedHosts = 'spotify.link', 'spotify.app.link', 'spotify-alternate.app.link', 'open.spotify.com'
$idPattern = '(?:open\.spotify\.com/socialsession/|spotify://socialsession/|spotify:socialsession:)([A-Za-z0-9]+)'

$id = $null
$current = [uri]$Url
for ($hop = 0; $hop -lt 5 -and -not $id; $hop++) {
    if ($current.Scheme -ne 'https' -or $allowedHosts -notcontains $current.Host) {
        throw "Stopped: $($current.Host) is not a Spotify link host."
    }
    if ($current.AbsoluteUri -match $idPattern) { $id = $Matches[1]; break }

    $request = [System.Net.HttpWebRequest]::Create($current)
    $request.AllowAutoRedirect = $false
    $request.Timeout = 10000
    $request.UserAgent = 'link-router-test'
    $response = $request.GetResponse()
    try {
        $status = [int]$response.StatusCode
        $location = $response.Headers['Location']
        $reader = New-Object System.IO.StreamReader($response.GetResponseStream())
        $buffer = New-Object char[] 262144
        $length = $reader.ReadBlock($buffer, 0, $buffer.Length)
        $body = New-Object string($buffer, 0, $length)
    } finally {
        $response.Close()
    }
    Write-Host "Step $($hop + 1): $($current.Host) answered $status"

    if ($status -ge 300 -and $status -lt 400 -and $location) {
        $current = New-Object System.Uri($current, $location)
    } elseif ($body -match $idPattern) {
        $id = $Matches[1]
    } else {
        break
    }
}

if (-not $id) { throw 'No Jam address found. The link may have expired or may not be a Jam.' }

Write-Host "Found a Jam address (ID hidden, $($id.Length) characters)."
if ($DryRun) { Write-Host 'Dry run: nothing was opened.'; return }

Start-Process "spotify:socialsession:$id"
Write-Host 'Sent to Spotify. A "Join" window should appear there; nothing is joined until you click it.'
