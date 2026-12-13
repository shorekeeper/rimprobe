#Requires -Version 7.3
# Line editing with history and completion.

function Get-RimHistory {
    if (-not $global:RimHistory) {
        $global:RimHistory = [System.Collections.Generic.List[string]]::new()
        $path = Join-Path $global:TraceDir 'shell_history.txt'
        if (Test-Path -LiteralPath $path) {
            foreach ($line in Get-Content -LiteralPath $path | Select-Object -Last 500) {
                if ($line) { $global:RimHistory.Add($line) }
            }
        }
    }
    return , $global:RimHistory
}

function Add-RimHistory {
    param([string]$Line)
    if (-not $Line -or -not $Line.Trim()) { return }
    $history = Get-RimHistory
    if ($history.Count -gt 0 -and $history[$history.Count - 1] -eq $Line) { return }
    $history.Add($Line)
    try { Add-Content -LiteralPath (Join-Path $global:TraceDir 'shell_history.txt') -Value $Line -Encoding utf8 } catch { }
}

function Get-RimCommonPrefix {
    param([string[]]$Items)
    $prefix = $Items[0]
    foreach ($item in $Items) {
        $shared = 0
        while ($shared -lt $prefix.Length -and $shared -lt $item.Length -and $prefix[$shared] -eq $item[$shared]) { $shared++ }
        $prefix = $prefix.Substring(0, $shared)
    }
    return $prefix
}

# Candidates for the last token of a line: command names for the first
# token of a chain segment, the options of the command for the others.
function Get-RimCompletions {
    param([string]$Line)

    try {
        $segments = @(Split-RimCommandChain -Line $Line -AllowIncomplete)
        if ($segments.Count -gt 0) { $Line = $segments[-1].Text }
        $tokens = @(Split-RimTokens -Line $Line -AllowIncomplete)
    } catch { return @() }

    $endsSpace = $Line -match '\s$'
    $prefix = if ($tokens.Count -gt 0 -and -not $endsSpace) { $tokens[-1] } else { '' }
    $index = if ($endsSpace) { $tokens.Count } else { [math]::Max(0, $tokens.Count - 1) }
    if ($index -eq 0) {
        $names = @($global:RimCommands.Keys) + @($global:UserAliases.Keys) + @('clear', 'exit', 'repeat')
        return @($names | Where-Object { $_ -like "$prefix*" } | Sort-Object -Unique)
    }
    $command = $tokens[0].ToLowerInvariant()
    if ($global:Aliases.ContainsKey($command)) { $command = $global:Aliases[$command] }
    if ($global:RimCommands.Contains($command)) {
        return @($global:RimCommands[$command].Options | Where-Object { $_ -like "$prefix*" })
    }
    return @()
}

# Reads one line. Control C gives an empty line, Control D on an empty line
# gives exit.
function Read-RimLine {
    param([scriptblock]$RenderPrompt)

    if ([Console]::IsInputRedirected) { return [Console]::In.ReadLine() }
    $buffer = ''
    $cursor = 0
    $left = [Console]::CursorLeft
    $top = [Console]::CursorTop
    $history = Get-RimHistory
    $at = $history.Count
    $saved = ''

    $previous = [Console]::TreatControlCAsInput
    [Console]::TreatControlCAsInput = $true
    try {
        while ($true) {
            # The line is redrawn whole; it may wrap and may scroll the buffer.
            $width = [math]::Max(1, [Console]::WindowWidth)
            $height = [Console]::BufferHeight
            $rows = [math]::Floor(($left + $buffer.Length) / $width)
            if ($top + $rows -ge $height) { $top = [math]::Max(0, $height - 1 - $rows) }
            [Console]::SetCursorPosition($left, $top)
            [Console]::Out.Write($buffer + "`e[0J")
            $position = $left + $cursor
            [Console]::SetCursorPosition($position % $width, [math]::Min($height - 1, $top + [math]::Floor($position / $width)))

            $key = [Console]::ReadKey($true)
            $control = ($key.Modifiers -band [ConsoleModifiers]::Control) -ne 0
            if ($key.Key -eq [ConsoleKey]::Enter) {
                [Console]::Out.Write("`n")
                Add-RimHistory $buffer
                return $buffer
            } elseif ($control -and $key.Key -eq [ConsoleKey]::C) {
                [Console]::Out.Write("^C`n")
                return ''
            } elseif ($control -and $key.Key -eq [ConsoleKey]::D -and $buffer.Length -eq 0) {
                [Console]::Out.Write("`n")
                return 'exit'
            } elseif ($key.Key -eq [ConsoleKey]::Backspace) {
                if ($cursor -gt 0) { $buffer = $buffer.Remove($cursor - 1, 1); $cursor-- }
            } elseif ($key.Key -eq [ConsoleKey]::Delete) {
                if ($cursor -lt $buffer.Length) { $buffer = $buffer.Remove($cursor, 1) }
            } elseif ($key.Key -eq [ConsoleKey]::LeftArrow) {
                if ($cursor -gt 0) { $cursor-- }
            } elseif ($key.Key -eq [ConsoleKey]::RightArrow) {
                if ($cursor -lt $buffer.Length) { $cursor++ }
            } elseif ($key.Key -eq [ConsoleKey]::Home) { $cursor = 0 }
            elseif ($key.Key -eq [ConsoleKey]::End) { $cursor = $buffer.Length }
            elseif ($key.Key -eq [ConsoleKey]::Escape) { $buffer = ''; $cursor = 0 }
            elseif ($key.Key -eq [ConsoleKey]::UpArrow) {
                if ($at -gt 0) {
                    if ($at -eq $history.Count) { $saved = $buffer }
                    $at--
                    $buffer = $history[$at]
                    $cursor = $buffer.Length
                }
            } elseif ($key.Key -eq [ConsoleKey]::DownArrow) {
                if ($at -lt $history.Count) {
                    $at++
                    $buffer = if ($at -eq $history.Count) { $saved } else { $history[$at] }
                    $cursor = $buffer.Length
                }
            } elseif ($key.Key -eq [ConsoleKey]::Tab) {
                if ($cursor -eq $buffer.Length) {
                    $start = $buffer.LastIndexOf(' ') + 1
                    $candidates = @(Get-RimCompletions -Line $buffer)
                    if ($candidates.Count -eq 1) {
                        $buffer = $buffer.Substring(0, $start) + $candidates[0]
                    } elseif ($candidates.Count -gt 1) {
                        $common = Get-RimCommonPrefix $candidates
                        if ($common.Length -gt $buffer.Length - $start) {
                            $buffer = $buffer.Substring(0, $start) + $common
                        } else {
                            # Nothing more to add: the candidates are listed
                            # and the prompt is drawn again below them.
                            [Console]::Out.Write("`n")
                            Write-Host ('    ' + ($candidates -join '  ')) -ForegroundColor DarkGray
                            if ($RenderPrompt) { & $RenderPrompt }
                            $left = [Console]::CursorLeft
                            $top = [Console]::CursorTop
                        }
                    }
                    $cursor = $buffer.Length
                }
            } elseif ($key.KeyChar -and -not [char]::IsControl($key.KeyChar)) {
                $buffer = $buffer.Insert($cursor, $key.KeyChar)
                $cursor++
                $at = $history.Count
            }
        }
    } finally {
        [Console]::TreatControlCAsInput = $previous
    }
}