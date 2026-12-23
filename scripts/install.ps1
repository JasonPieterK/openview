<#
Downloads, checks and installs OpenView for the current user, then registers the MCP
server with Claude Code. No admin rights. Use -WhatIf to see the steps only.
#>
[CmdletBinding(SupportsShouldProcess)]
param(
    # A setup file already on this computer. Without it the latest release is downloaded.
    [string]$Setup,
    # Expected SHA-256 of -Setup.
    [string]$Sha256,
    [string]$Release = 'https://github.com/JasonPieterK/openview/releases/latest/download'
)
$ErrorActionPreference = 'Stop'

if (-not $Setup) {
    $dir = Join-Path ([IO.Path]::GetTempPath()) ('openview-' + [guid]::NewGuid().ToString('n'))
    New-Item -ItemType Directory -Path $dir -WhatIf:$false | Out-Null
    $Setup = Join-Path $dir 'OpenView-Setup.exe'
    try {
        Invoke-WebRequest "$Release/OpenView-Setup.exe" -OutFile $Setup -UseBasicParsing
        Invoke-WebRequest "$Release/OpenView-Setup.exe.sha256" -OutFile "$Setup.sha256" -UseBasicParsing
    } catch {
        throw "Download failed: $($_.Exception.Message) Fix: check that a release is published, or pass -Setup with a file you have."
    }
    $Sha256 = ((Get-Content "$Setup.sha256" -Raw).Trim() -split '\s+')[0]
}

if (-not $Sha256) { throw 'No checksum. Fix: pass -Sha256 with the value published next to the file.' }
$actual = (Get-FileHash $Setup -Algorithm SHA256).Hash
if ($actual -ne $Sha256.Trim()) {
    throw "Checksum differs (expected $Sha256, got $actual). Fix: do not run this file; download it again."
}
Write-Host 'Checksum matches.'

$app = Join-Path $env:LOCALAPPDATA 'Programs\OpenView\OpenView.exe'
if ($PSCmdlet.ShouldProcess($Setup, 'Install silently')) {
    Start-Process $Setup -ArgumentList '/S' -Wait
    if (-not (Test-Path $app)) { throw "Install did not finish: $app is missing. Fix: run the setup file by hand and read its message." }
    Write-Host "Installed: $app"
}

if (Get-Command claude -ErrorAction SilentlyContinue) {
    if ($PSCmdlet.ShouldProcess('Claude Code', 'Add the openview MCP server')) {
        claude mcp add openview -- $app --mcp
    }
} else {
    Write-Host "Claude Code not found. Register this command with your agent: `"$app`" --mcp"
}
Write-Host 'Next: open OpenView, press Agent at the bottom and switch control on.'
