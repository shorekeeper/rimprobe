#Requires -Version 7.3
# Command implementations over the build, version and host tools.

# Source policy: ASCII text, and no external dependency in the manifest.
function Invoke-RimAudit {
    $problems = [System.Collections.Generic.List[string]]::new()
    $files = @(Get-RimSourceFiles)
    foreach ($file in $files) {
        $text = [System.Text.Encoding]::Latin1.GetString([System.IO.File]::ReadAllBytes($file.FullName))
        if ([regex]::IsMatch($text, '[^\x00-\x7F]')) {
            $problems.Add('Non-ASCII source: ' + [System.IO.Path]::GetRelativePath($global:RimRoot, $file.FullName))
        }
    }

    $manifest = [System.IO.File]::ReadAllText((Join-Path $global:RimRoot 'Cargo.toml'))
    $tables = [regex]::Matches($manifest, '(?m)^\s*\[[^\r\n]*dependencies[^\r\n]*\]\s*$')
    if ($tables.Count -ne 1 -or $tables[0].Value.Trim() -ne '[dependencies]') {
        $problems.Add('The manifest must contain exactly one plain dependencies table.')
    } else {
        $body = [regex]::Match($manifest, '(?ms)^\[dependencies\][ \t]*\r?\n(.*?)(?=^\[|\z)').Groups[1].Value
        foreach ($line in $body -split "`n") {
            if ($line.Trim() -and -not $line.Trim().StartsWith('#')) {
                $problems.Add('External Cargo dependencies are prohibited.')
                break
            }
        }
    }
    if ($problems.Count -gt 0) {
        return (New-RimResult -ExitCode 1 -Failed $problems.Count -Output $problems.ToArray())
    }
    return (New-RimResult -Passed 1 -Output @("Audit passed: $($files.Count) files are ASCII, no dependencies."))
}

function Invoke-RimDoctor {
    $lines = [System.Collections.Generic.List[string]]::new()
    $failures = 0
    $lines.Add("PowerShell: $($PSVersionTable.PSVersion)")
    if (-not $IsWindows) { $failures++; $lines.Add('Windows is required.') }
    foreach ($name in @('cargo', 'rustc')) {
        $result = Invoke-RimNative -Name $name -Arguments @('--version')
        foreach ($line in $result.Output) { $lines.Add($line) }
        if ($result.ExitCode -ne 0) { $failures++ }
    }
    $icon = Test-Path -LiteralPath (Join-Path $global:RimRoot 'assets/rimprobe.ico') -PathType Leaf
    $lines.Add("Icon assets/rimprobe.ico: $(if ($icon) { 'present' } else { 'absent; builds carry the default icon' })")
    $git = Get-Command git -CommandType Application -ErrorAction SilentlyContinue
    $lines.Add("Optional Git: $(if ($git) { 'present' } else { 'absent' })")
    return (New-RimResult -ExitCode ([int]($failures -gt 0)) -Failed $failures -Output $lines.ToArray())
}

function Invoke-RimStatus {
    $stats = Get-RsFileStats
    $identity = Get-RimVersionText (Read-RimVersion)
    $lines = [System.Collections.Generic.List[string]]::new()
    $lines.Add("Rimprobe $($identity.Version) | $($identity.Label)")
    $lines.Add("Rust source: $($stats.Files) files, $($stats.Lines) lines, $($stats.Bytes) bytes.")
    $lines.Add("Variants: $(@(Get-RimVariantNames) -join ', ').")
    $git = Invoke-RimNative -Name git -Arguments @('-C', $global:RimRoot, 'status', '--short', '--branch')
    if ($git.ExitCode -eq 0) { foreach ($line in $git.Output) { $lines.Add($line) } }
    else { $lines.Add('Git status: unavailable or outside a repository.') }
    return (New-RimResult -Output $lines.ToArray())
}

# Checks of the shell itself: the grammar, the version rules and the syntax
# of every script.
function Invoke-RimToolsTest {
    $passed = 0
    $failures = [System.Collections.Generic.List[string]]::new()
    $cases = [ordered]@{
        'Quoted chain operators' = {
            $items = @(Split-RimCommandChain 'alias x "audit && status"; help')
            $items.Count -eq 2 -and $items[1].Op -eq ';'
        }
        'Single-quoted token and empty argument' = {
            $items = @(Split-RimTokens "alias x 'a b' ''")
            $items.Count -eq 4 -and $items[2] -eq 'a b' -and $items[3] -eq ''
        }
        'Token round trip' = {
            $value = "a b'c;d"
            $items = @(Split-RimTokens (ConvertTo-RimToken $value))
            $items.Count -eq 1 -and $items[0] -eq $value
        }
        'Incomplete chain rejection' = {
            try { $null = Split-RimCommandChain 'audit &&'; $false } catch { $true }
        }
        'Unclosed quote rejection' = {
            try { $null = Split-RimTokens 'help "bad'; $false } catch { $true }
        }
        'Explicit result contract' = {
            $result = New-RimResult -ExitCode 2 -Status BLOCKED
            $result.ExitCode -eq 2 -and $result.Status -eq 'BLOCKED'
        }
        'Variants publish under distinct names' = {
            $names = @(Get-RimVariantTable | ForEach-Object { $_.FileName })
            $names.Count -ge 2 -and @($names | Sort-Object -Unique).Count -eq $names.Count
        }
        'Every command has an adapter' = {
            foreach ($name in $global:RimCommands.Keys) {
                if (-not (Test-Path -LiteralPath (Join-Path $global:RimCommandDir "cmd_$name.ps1"))) {
                    throw "Missing adapter: $name"
                }
            }
            $true
        }
    }
    foreach ($name in $cases.Keys) {
        try {
            if (& $cases[$name]) { $passed++ } else { $failures.Add("FAIL: $name") }
        } catch { $failures.Add("FAIL: $name; $($_.Exception.Message)") }
    }

    foreach ($file in Get-RimSourceFiles | Where-Object { $_.Extension -eq '.ps1' }) {
        $tokens = $null
        $parseErrors = $null
        $null = [System.Management.Automation.Language.Parser]::ParseFile($file.FullName, [ref]$tokens, [ref]$parseErrors)
        if ($parseErrors.Count -gt 0) {
            foreach ($item in $parseErrors) { $failures.Add("FAIL: $($file.Name): $($item.Message)") }
        } else { $passed++ }
    }

    $versions = Invoke-RimVersionTests
    $passed += $versions.Passed
    foreach ($line in $versions.Output) { $failures.Add($line) }

    if ($failures.Count -gt 0) {
        return (New-RimResult -ExitCode 1 -Passed $passed -Failed $failures.Count -Output $failures.ToArray())
    }
    return (New-RimResult -Passed $passed -Output @("Host checks passed: $passed."))
}

# Runs the selected gates in order. The first one that fails ends the run,
# so a build is published only behind gates that passed.
function Invoke-RimCi {
    param([string[]]$Arguments = @())

    try {
        $options = Read-RimBuildOptions $Arguments -DefaultVariant all
    } catch {
        return (New-RimResult -ExitCode 2 -Output @($_.Exception.Message))
    }
    $known = @('audit', 'tools', 'test', 'build')
    foreach ($name in $options.Remaining) {
        if ($name -cnotin $known) { return (New-RimResult -ExitCode 2 -Output @("Unknown CI phase: $name")) }
    }
    $active = @($known | Where-Object { $options.Remaining.Count -eq 0 -or $_ -cin $options.Remaining })
    if ($options.Assign -and 'build' -cnotin $active) {
        return (New-RimResult -ExitCode 2 -Output @('--assign requires the build phase.'))
    }

    $rows = [System.Collections.Generic.List[string]]::new()
    $passed = 0
    $failed = 0
    $skipped = 0
    foreach ($name in $known) {
        if ($name -cnotin $active -or $failed -gt 0) {
            $skipped++
            $rows.Add("$name : SKIP")
            continue
        }
        $watch = [System.Diagnostics.Stopwatch]::StartNew()
        $phase = switch ($name) {
            audit { Invoke-RimAudit }
            tools { Invoke-RimToolsTest }
            test { Invoke-RimCargoTest }
            build {
                $arguments = @('release', "--variant=$($options.Variant)")
                if ($options.Assign) { $arguments += "--assign=$($options.Assign)" }
                if ($options.IgnoreIncrement) { $arguments += '--ignore-increment' }
                Invoke-RimBuildCommand -Arguments $arguments
            }
        }
        $rows.Add("$name : $($phase.Status) ($(Format-Duration $watch.Elapsed.TotalMilliseconds))")
        foreach ($line in $phase.Output) { $rows.Add("  $line") }
        if ($phase.ExitCode -ne 0) { $failed++ } else { $passed++ }
    }
    $rows.Add("CI: passed=$passed failed=$failed skipped=$skipped")
    return (New-RimResult -ExitCode ([int]($failed -gt 0)) -Passed $passed -Failed $failed `
        -Skipped $skipped -Output $rows.ToArray())
}

function Invoke-RimAction {
    param([string]$Name, [string[]]$Arguments = @())

    switch ($Name) {
        help {
            $lines = foreach ($key in $global:RimCommands.Keys) {
                '{0,-8} {1}' -f $key, $global:RimCommands[$key].Summary
            }
            return (New-RimResult -Output (@('Rimprobe command shell', '') + $lines + @(
                '',
                'build [dev|release] [--variant=gui|console|all] [--assign=NAME] [--ignore-increment]',
                '  A release build takes the next patch number and is copied to publish/builds/VERSION.',
                '  --assign starts the next minor version under a name; --ignore-increment keeps the number.',
                'ci [audit] [tools] [test] [build] with the same options; builds release, every variant.',
                'Built-ins: clear, repeat, exit. Chains: && on success, || on failure, ; always.'
            )))
        }
        doctor { return (Invoke-RimDoctor) }
        audit { return (Invoke-RimAudit) }
        status { return (Invoke-RimStatus) }
        assign { return (Invoke-RimAssign -Arguments $Arguments) }
        { $_ -in 'build', 'check' } {
            return (Invoke-RimBuildCommand -Arguments $Arguments -CheckOnly:($Name -eq 'check'))
        }
        test {
            $what = if ($Arguments.Count -eq 0) { 'all' } else { $Arguments[0] }
            if ($Arguments.Count -gt 1 -or $what -cnotin 'tools', 'rust', 'all') {
                return (New-RimResult -ExitCode 2 -Output @('Usage: test [tools|rust|all]'))
            }
            if ($what -ceq 'tools') { return (Invoke-RimToolsTest) }
            if ($what -ceq 'rust') { return (Invoke-RimCargoTest) }
            return (Invoke-RimCi -Arguments @('tools', 'test'))
        }
        ci { return (Invoke-RimCi -Arguments $Arguments) }
        trace {
            if ($Arguments.Count -gt 1 -or ($Arguments.Count -eq 1 -and $Arguments[0] -notin 'last', 'list')) {
                return (New-RimResult -ExitCode 2 -Output @('Usage: trace [last|list]'))
            }
            $files = @(Get-ChildItem -LiteralPath $global:TraceDir -Filter '*.json' -File |
                Sort-Object LastWriteTimeUtc -Descending)
            if ($Arguments.Count -eq 1 -and $Arguments[0] -eq 'list') {
                return (New-RimResult -Output @($files | ForEach-Object { $_.Name }))
            }
            if ($files.Count -eq 0) { return (New-RimResult -Output @('No command trace exists.')) }
            $entries = @([System.IO.File]::ReadAllText($files[0].FullName) | ConvertFrom-Json)
            $entry = @($entries | Where-Object { $_.Command -ne 'trace' } | Select-Object -Last 1)
            if ($entry.Count -eq 0) { return (New-RimResult -Output @('No command other than trace was recorded.')) }
            $head = "$($entry[0].Timestamp) | $($entry[0].Command) $($entry[0].Args) | $($entry[0].Status), exit $($entry[0].ExitCode)"
            return (New-RimResult -Output (@($head) + @($entry[0].OutputTail)))
        }
        alias {
            if ($Arguments.Count -eq 0) {
                $lines = foreach ($key in $global:UserAliases.Keys | Sort-Object) { "$key = $($global:UserAliases[$key])" }
                return (New-RimResult -Output @($lines))
            }
            if ($Arguments[0] -eq 'remove' -and $Arguments.Count -eq 2) {
                Set-RimUserAlias -Name $Arguments[1]
            } elseif ($Arguments.Count -ge 2 -and $Arguments[0] -match '^[a-zA-Z][a-zA-Z0-9_-]*$') {
                if ($Arguments[0] -in 'exit', 'clear', 'repeat') { throw 'Reserved alias name.' }
                $expansion = $Arguments[1..($Arguments.Count - 1)] -join ' '
                if ($expansion -match '[^\x20-\x7E]') { throw 'Alias expansion must be printable ASCII.' }
                $null = Split-RimCommandChain $expansion
                Set-RimUserAlias -Name $Arguments[0] -Expansion $expansion
            } else {
                return (New-RimResult -ExitCode 2 -Output @('Usage: alias; alias NAME "COMMAND LINE"; alias remove NAME'))
            }
            $global:UserAliases = (Import-RimConfig).Aliases
            return (New-RimResult -Output @('Alias configuration saved.'))
        }
        clean {
            $leaves = @{ target = 'target'; traces = '.rimprobe_trace'; publish = 'publish' }
            if ($Arguments.Count -ne 2 -or -not $leaves.ContainsKey($Arguments[0]) -or $Arguments[1] -ne '--yes') {
                return (New-RimResult -ExitCode 2 -Output @('Usage: clean target|traces|publish --yes'))
            }
            $leaf = $leaves[$Arguments[0]]
            $path = Join-Path $global:RimRoot $leaf
            if (Test-Path -LiteralPath $path) {
                $items = @((Get-Item -LiteralPath $path -Force)) + @(Get-ChildItem -LiteralPath $path -Recurse -Force)
                if (@($items | Where-Object { $_.Attributes -band [System.IO.FileAttributes]::ReparsePoint }).Count -gt 0) {
                    throw 'Cleanup refuses reparse points.'
                }
                Remove-Item -LiteralPath $path -Recurse -Force
            }
            # The running session still writes its trace and history there.
            $null = New-Item -ItemType Directory -Path $global:TraceDir -Force
            return (New-RimResult -Output @("Removed generated directory: $leaf"))
        }
        default { return (New-RimResult -ExitCode 2 -Output @("Unknown action: $Name")) }
    }
}