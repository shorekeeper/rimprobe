#Requires -Version 7.3
# Loads the host functions into the scope of the entry script.

$rimToolPath = $PSScriptRoot
$rimProjectPath = [System.IO.Path]::GetFullPath((Join-Path $rimToolPath '..'))
if (Get-Command Invoke-RimAction -ErrorAction SilentlyContinue) {
    if ($global:RimRoot -ne $rimProjectPath) {
        throw 'Start a fresh PowerShell process before loading another project.'
    }
    return
}

$global:RimRoot = $rimProjectPath
$global:RimCommandDir = Join-Path $rimProjectPath 'commands'
$global:TraceDir = Join-Path $rimProjectPath '.rimprobe_trace'
$global:SessionId = (Get-Date -Format 'yyyyMMdd_HHmmss_fff') + "_$PID"
$global:CommandCount = 0
$global:ErrorCount = 0
$global:LastResult = $null
$global:LastLine = ''
$global:RimExitRequested = $false
$null = New-Item -ItemType Directory -Path $global:TraceDir -Force

foreach ($name in @(
    '_common.ps1', '_config.ps1', '_input.ps1', '_host.ps1', '_registry.ps1',
    '_readline.ps1', '_version.ps1', '_build.ps1', '_actions.ps1'
)) {
    . (Join-Path $rimToolPath $name)
}
$config = Import-RimConfig
$global:UserAliases = $config.Aliases
$global:StartupLine = $config.Startup