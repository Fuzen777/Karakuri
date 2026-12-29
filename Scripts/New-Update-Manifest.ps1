<#
  Signs the setup program and the portable zip in -Files, and writes latest.json, which Karakuri reads to find its
  updates, and notes.md, this version's part of CHANGELOG.md, beside them.
  The key comes from TAURI_SIGNING_PRIVATE_KEY and TAURI_SIGNING_PRIVATE_KEY_PASSWORD.
#>
param(
    [Parameter(Mandatory)] [string] $Version,
    [Parameter(Mandatory)] [string] $Files,
    [Parameter(Mandatory)] [string] $BaseUrl
)

$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$Files = (Resolve-Path -LiteralPath $Files).Path
if (-not $env:TAURI_SIGNING_PRIVATE_KEY) { throw "The signing key is missing. Run Scripts/New-Signing-Key.ps1 first." }

$notes = ""
$changelog = Join-Path $root "CHANGELOG.md"
if (Test-Path -LiteralPath $changelog) {
    $section = [regex]::Match((Get-Content -LiteralPath $changelog -Raw -Encoding utf8), "(?ms)^## v?$([regex]::Escape($Version))(?=\s|$)[^\n]*\n(.*?)(?=^## |\z)")
    $notes = $section.Groups[1].Value.Trim()
}
if (-not $notes) { Write-Warning "CHANGELOG.md says nothing about $Version, so its release notes are empty." }

$platforms = [ordered]@{}
foreach ($kind in @(@("windows-x86_64", "Karakuri-$Version-setup.exe"), @("windows-x86_64-portable", "Karakuri-$Version-portable.zip"))) {
    $platform, $name = $kind
    $path = Join-Path $Files $name
    if (-not (Test-Path -LiteralPath $path)) { throw "$name is missing." }
    Push-Location (Join-Path $root "karakuri")
    try { & npx.cmd --no-install tauri signer sign --app-version $Version $path | Out-Host } finally { Pop-Location }
    if ($LASTEXITCODE -ne 0) { throw "Couldn't sign $name." }
    $platforms[$platform] = [ordered]@{
        signature = (Get-Content -LiteralPath "$path.sig" -Raw).Trim()
        url       = "$BaseUrl/$name"
    }
}

$manifest = [ordered]@{
    version   = $Version
    notes     = $notes
    pub_date  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    platforms = $platforms
}
$utf8 = [Text.UTF8Encoding]::new($false)
[IO.File]::WriteAllText((Join-Path $Files "latest.json"), ($manifest | ConvertTo-Json -Depth 5), $utf8)
[IO.File]::WriteAllText((Join-Path $Files "notes.md"), $notes, $utf8)
