<#
  Makes the key Karakuri's own updates are signed with, once. Asks for its password twice, then:
  - keeps the private key in -Path, outside the repository,
  - writes the public one to tauri.conf.json, to commit,
  - with -Upload, stores the private key and its password as secrets of the GitHub repository.
  Every installed copy trusts this key only. Without it, none of them can be updated again.
#>
param(
    [string] $Path = (Join-Path $HOME ".tauri\karakuri.key"),
    [string] $Repository = "Fuzen777/Karakuri",
    [switch] $Upload
)

$ErrorActionPreference = "Stop"
$app = Join-Path (Split-Path $PSScriptRoot -Parent) "karakuri"
$configPath = Join-Path $app "src-tauri\tauri.conf.json"
if (Test-Path -LiteralPath $Path) { throw "There is already a key at $Path. Replacing it would cut off every copy that trusts it." }
$config = [IO.File]::ReadAllText($configPath)
if ($config -notmatch '"pubkey": ""') { throw "tauri.conf.json already has a public key." }

$first = Read-Host "Password for the new key" -AsSecureString
$again = Read-Host "The same password again" -AsSecureString
$password = [Net.NetworkCredential]::new("", $first).Password
if (-not $password) { throw "The key needs a password." }
if ($password -cne [Net.NetworkCredential]::new("", $again).Password) { throw "The two passwords differ. Nothing was made." }

New-Item -ItemType Directory -Force -Path (Split-Path $Path -Parent) | Out-Null
Push-Location $app
# Through the environment, so the password isn't in the list of running programs and any character works.
$env:KEY_PATH = $Path
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $password
$sample = New-TemporaryFile
try {
    & node -e "require('@tauri-apps/cli').run(['signer', 'generate', '--ci', '-w', process.env.KEY_PATH, '--password=' + process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD], 'tauri').catch(() => process.exit(1))" | Out-Null
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $Path)) { throw "Couldn't make the key." }
    & npx.cmd --no-install tauri signer sign --private-key-path $Path $sample.FullName | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "The key was made at $Path, but signing with it failed." }
} finally {
    Remove-Item Env:KEY_PATH, Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD
    Remove-Item -LiteralPath $sample.FullName, "$($sample.FullName).sig" -ErrorAction Ignore
    Pop-Location
}
$public = [IO.File]::ReadAllText("$Path.pub").Trim()
[IO.File]::WriteAllText($configPath, $config.Replace('"pubkey": ""', "`"pubkey`": `"$public`""), [Text.UTF8Encoding]::new($false))
"The private key is in $Path, and tauri.conf.json has the public one."

if ($Upload) {
    [IO.File]::ReadAllText($Path).Trim() | gh secret set TAURI_SIGNING_PRIVATE_KEY --repo $Repository
    if ($LASTEXITCODE -ne 0) { throw "The key was made, but GitHub didn't take it." }
    $password | gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD --repo $Repository
    if ($LASTEXITCODE -ne 0) { throw "GitHub took the key, but not its password." }
    "GitHub has the key and its password."
}
"Back up the key file and its password now, somewhere other than this PC."
