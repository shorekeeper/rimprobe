#Requires -Version 7.3
# Command results, native invocation, active-source discovery and traces.

function New-RimResult {
    param(
        [int]$ExitCode = 0,
        [string[]]$Output = @(),
        [string]$Status = '',
        [int]$Passed = 0,
        [int]$Failed = 0,
        [int]$Skipped = 0
    )
    if (-not $Status) { $Status = if ($ExitCode -eq 0) { 'PASS' } else { 'FAIL' } }
    return [pscustomobject]@{
        ExitCode = $ExitCode; Status = $Status; Output = [string[]]$Output
        Passed = $Passed; Failed = $Failed; Skipped = $Skipped
    }
}

function Write-RimResultOutput {
    param([object]$Result)
    foreach ($line in $Result.Output) { Write-Host $line }
}

# Runs an executable and captures both of its streams as lines.
function Invoke-RimNative {
    param([string]$Name, [string[]]$Arguments = @())

    $command = Get-Command $Name -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($null -eq $command) {
        return [pscustomobject]@{ ExitCode = 1; Output = [string[]]@("Executable not found: $Name") }
    }
    $lines = @(& $command.Source @Arguments 2>&1 | ForEach-Object { "$_" })
    return [pscustomobject]@{ ExitCode = [int]$LASTEXITCODE; Output = [string[]]$lines }
}

# The files the audit and the host checks go through: text sources only.
function Get-RimSourceFiles {
    $files = [System.Collections.Generic.List[object]]::new()
    foreach ($name in @('Cargo.toml', 'build.rs', 'version.json', 'shell.ps1')) {
        $path = Join-Path $global:RimRoot $name
        if (Test-Path -LiteralPath $path -PathType Leaf) { $files.Add((Get-Item -LiteralPath $path)) }
    }
    foreach ($directory in @('src', 'tools', 'commands')) {
        $path = Join-Path $global:RimRoot $directory
        if (Test-Path -LiteralPath $path -PathType Container) {
            foreach ($file in Get-ChildItem -LiteralPath $path -Recurse -File) { $files.Add($file) }
        }
    }
    return @($files | Sort-Object FullName -Unique)
}

# Appends one command to the trace file of the session.
function Save-RimTrace {
    param([string]$Command, [string[]]$Arguments, [object]$Result, [double]$DurationMs)

    $entry = [pscustomobject]@{
        Index = $global:CommandCount
        Timestamp = Get-Date -Format 'yyyy-MM-dd HH:mm:ss.fff'
        Command = $Command
        Args = $Arguments -join ' '
        ExitCode = $Result.ExitCode
        Status = $Result.Status
        DurationMs = [math]::Round($DurationMs, 3)
        OutputTail = @($Result.Output | Select-Object -Last 50)
    }
    $path = Join-Path $global:TraceDir "$($global:SessionId).json"
    $entries = @()
    if (Test-Path -LiteralPath $path) {
        $entries = @([System.IO.File]::ReadAllText($path) | ConvertFrom-Json)
    }
    $entries += $entry
    $json = ConvertTo-Json -InputObject @($entries) -Depth 6
    $json = [regex]::Replace($json, '[^\x00-\x7F]', { param($match) '\u{0:x4}' -f [int][char]$match.Value })
    [System.IO.File]::WriteAllText($path, $json, [System.Text.Encoding]::ASCII)
}