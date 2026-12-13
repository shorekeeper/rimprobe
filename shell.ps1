#Requires -Version 7.3
# Rimprobe shell. Interactive input, or one command line given as arguments.

param(
    [Parameter(ValueFromRemainingArguments)]
    [string[]]$DirectArgs
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'tools/bootstrap.ps1')

function Write-RimPrompt {
    Write-Host -NoNewline 'rimprobe' -ForegroundColor Cyan
    $branch = Invoke-RimNative -Name git -Arguments @('-C', $global:RimRoot, 'branch', '--show-current')
    if ($branch.ExitCode -eq 0 -and $branch.Output.Count -gt 0 -and $branch.Output[0].Trim()) {
        Write-Host -NoNewline " $($branch.Output[0].Trim())" -ForegroundColor Green
    }
    if ($global:ErrorCount -gt 0) { Write-Host -NoNewline " $($global:ErrorCount)err" -ForegroundColor Red }
    Write-Host -NoNewline '> ' -ForegroundColor DarkGray
}

function Invoke-RimShellCommand {
    param([string]$Name, [string[]]$Arguments = @())

    $global:CommandCount++
    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    try {
        if (-not $global:RimCommands.Contains($Name)) {
            $result = New-RimResult -ExitCode 2 -Output @("Unknown command: $Name")
        } else {
            $path = Join-Path $global:RimCommandDir "cmd_$Name.ps1"
            $returned = @(& $path -RawArgs $Arguments)
            if ($returned.Count -ne 1 -or $null -eq $returned[0].PSObject.Properties['ExitCode']) {
                throw "Invalid command result: $Name"
            }
            $result = $returned[0]
        }
    } catch {
        $result = New-RimResult -ExitCode 1 -Output @($_.Exception.Message)
    }
    $watch.Stop()

    Write-RimResultOutput -Result $result
    $color = if ($result.Status -eq 'BLOCKED') { 'Yellow' } elseif ($result.ExitCode -ne 0) { 'Red' } else { 'Green' }
    Write-Host "  $($result.Status) | $(Format-Duration $watch.Elapsed.TotalMilliseconds)" -ForegroundColor $color
    if ($result.ExitCode -ne 0) { $global:ErrorCount++ }
    $global:LastResult = $result
    try {
        Save-RimTrace -Command $Name -Arguments $Arguments -Result $result -DurationMs $watch.Elapsed.TotalMilliseconds
    } catch {
        Write-Host "  Trace write failed: $($_.Exception.Message)" -ForegroundColor Yellow
    }
}

function Invoke-RimLine {
    param([string]$Line, [int]$Depth = 0)

    if ($Depth -gt 8) { throw 'Alias or repeat recursion exceeded the allowed depth.' }
    $lastOk = $true
    foreach ($segment in @(Split-RimCommandChain -Line $Line)) {
        $execute = switch ($segment.Op) {
            first { $true }
            ';' { $true }
            '&&' { $lastOk }
            '||' { -not $lastOk }
        }
        if (-not $execute) { continue }

        $tokens = @(Split-RimTokens -Line $segment.Text)
        if ($tokens.Count -eq 0) { continue }
        $name = $tokens[0].ToLowerInvariant()
        [string[]]$arguments = @()
        if ($tokens.Count -gt 1) { $arguments = [string[]]$tokens[1..($tokens.Count - 1)] }

        if ($global:UserAliases.ContainsKey($name)) {
            $tail = @($arguments | ForEach-Object { ConvertTo-RimToken $_ }) -join ' '
            Invoke-RimLine -Line ($global:UserAliases[$name] + ' ' + $tail).Trim() -Depth ($Depth + 1)
        } else {
            if ($global:Aliases.ContainsKey($name)) { $name = $global:Aliases[$name] }
            if ($name -eq 'exit') {
                $global:RimExitRequested = $true
                $global:LastResult = New-RimResult
            } elseif ($name -eq 'clear') {
                if (-not [Console]::IsOutputRedirected) { [Console]::Clear() }
                $global:LastResult = New-RimResult
            } elseif ($name -eq 'repeat') {
                if ($global:LastLine) {
                    Invoke-RimLine -Line $global:LastLine -Depth ($Depth + 1)
                } else {
                    $global:LastResult = New-RimResult -ExitCode 2 -Output @('Nothing to repeat.')
                    Write-Host 'Nothing to repeat.' -ForegroundColor Yellow
                }
            } else {
                Invoke-RimShellCommand -Name $name -Arguments $arguments
            }
        }
        $lastOk = $null -ne $global:LastResult -and $global:LastResult.ExitCode -eq 0
        if ($global:RimExitRequested) { break }
    }
}

function Invoke-RimInputLine {
    param([string]$Line)

    try { Invoke-RimLine -Line $Line } catch {
        $global:LastResult = New-RimResult -ExitCode 2 -Output @($_.Exception.Message)
        $global:ErrorCount++
        Write-Host "Input error: $($_.Exception.Message)" -ForegroundColor Red
    }
    if ($Line.Trim() -notmatch '^(repeat|!!)(\s|$)') { $global:LastLine = $Line }
}

Push-Location -LiteralPath $global:RimRoot
try {
    if ($DirectArgs.Count -gt 0) {
        $line = if ($DirectArgs.Count -eq 1) { $DirectArgs[0] }
                else { @($DirectArgs | ForEach-Object { ConvertTo-RimToken $_ }) -join ' ' }
        Invoke-RimInputLine -Line $line
    } else {
        if (-not [Console]::IsInputRedirected) {
            Write-Host "`nRIMPROBE COMMAND SHELL" -ForegroundColor Cyan
            Write-Host 'help for commands | Tab completes | Up and Down step through history' -ForegroundColor DarkGray
        }
        if ($global:StartupLine) { Invoke-RimInputLine -Line $global:StartupLine }
        while (-not $global:RimExitRequested) {
            if ([Console]::IsInputRedirected) {
                $line = [Console]::In.ReadLine()
                if ($null -eq $line) { break }
            } else {
                Write-RimPrompt
                $line = Read-RimLine -RenderPrompt { Write-RimPrompt }
            }
            if (-not [string]::IsNullOrWhiteSpace($line)) { Invoke-RimInputLine -Line $line }
        }
        Write-Host "Session: $($global:CommandCount) commands, $($global:ErrorCount) failures." -ForegroundColor DarkGray
    }
    $code = if ($null -eq $global:LastResult) { 0 } else { $global:LastResult.ExitCode }
} finally { Pop-Location }

exit $code