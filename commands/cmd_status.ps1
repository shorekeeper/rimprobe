#Requires -Version 7.3
# Dispatches through the command registry and the result contract.

param(
    [Parameter(ValueFromRemainingArguments)]
    [AllowEmptyCollection()]
    [AllowEmptyString()]
    [string[]]$RawArgs = @()
)

$ErrorActionPreference = 'Stop'
if (-not (Get-Command Invoke-RimAction -ErrorAction SilentlyContinue)) {
    . (Join-Path $PSScriptRoot '../tools/bootstrap.ps1')
}
Invoke-RimAction -Name 'status' -Arguments $RawArgs