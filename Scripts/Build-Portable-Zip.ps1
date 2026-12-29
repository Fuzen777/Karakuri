# Packs a built Karakuri.exe into the portable zip, with the note that makes it keep its library beside itself.
param(
    [Parameter(Mandatory)] [string] $Program,
    [Parameter(Mandatory)] [string] $Out
)

$ErrorActionPreference = "Stop"
$stage = Join-Path ([IO.Path]::GetTempPath()) "karakuri-portable-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Path $stage | Out-Null
try {
    Copy-Item -LiteralPath $Program -Destination $stage
    $note = [ordered]@{
        schemaVersion = 1
        installKind   = "portable"
        dataLocation  = "local"
        _note         = "Managed by Fuzen-Kit. Controls install metadata and data storage location."
    }
    [IO.File]::WriteAllText((Join-Path $stage ".meta.json"), ($note | ConvertTo-Json), [Text.UTF8Encoding]::new($false))
    $Out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
    if (Test-Path -LiteralPath $Out) { Remove-Item -LiteralPath $Out }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory($stage, $Out)
} finally {
    Remove-Item -LiteralPath $stage -Recurse -Force
}
