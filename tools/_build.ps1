#Requires -Version 7.3
# Cargo execution, the build variants and the publication of release builds.
#
# A variant is a set of Cargo features and the name its executable is
# published under. Each variant has a target directory of its own, so the
# executables of two variants never replace each other.

function Get-RimVariantTable {
    return @(
        # No console window in a release build.
        [pscustomobject]@{ Name = 'gui'; Features = [string[]]@(); FileName = 'rimprobe.exe' },
        # Keeps the console window and the log written to it.
        [pscustomobject]@{ Name = 'console'; Features = [string[]]@('console'); FileName = 'rimprobe-console.exe' }
    )
}

function Get-RimVariantNames {
    foreach ($row in Get-RimVariantTable) { $row.Name }
}

function Get-RimVariant {
    param([string]$Name)
    $rows = @(Get-RimVariantTable | Where-Object { $_.Name -ceq $Name })
    if ($rows.Count -ne 1) { throw "Unknown build variant: $Name" }
    return $rows[0]
}

# Runs Cargo with its output on the console and returns its exit code. The
# output is not captured: Cargo draws its own progress.
function Invoke-RimCargo {
    param([string[]]$Arguments)

    $command = Get-Command cargo -CommandType Application -ErrorAction Stop | Select-Object -First 1
    Push-Location -LiteralPath $global:RimRoot
    try {
        & $command.Source @Arguments | Out-Host
        return [int]$LASTEXITCODE
    } finally { Pop-Location }
}

# Copies the release executable of a variant into publish/builds/VERSION
# and rewrites the hash list of that directory. Returns the published path.
function Publish-RimBuild {
    param([string]$Variant, [object]$Identity)

    $info = Get-RimVariant $Variant
    $source = Join-Path $global:RimRoot "target/variants/$Variant/release/rimprobe.exe"
    if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { throw "Cargo left no executable at $source" }
    $directory = Join-Path $global:RimRoot "publish/builds/$($Identity.Version)"
    $null = New-Item -ItemType Directory -Path $directory -Force
    $target = Join-Path $directory $info.FileName
    Copy-Item -LiteralPath $source -Destination $target -Force

    $sums = foreach ($file in Get-ChildItem -LiteralPath $directory -Filter '*.exe' -File | Sort-Object Name) {
        '{0}  {1}' -f (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant(), $file.Name
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $directory 'SHA256SUMS.txt'), (@($sums) -join "`n") + "`n", [System.Text.Encoding]::ASCII
    )
    return $target
}

# Builds or checks one variant in one profile. A release build is published.
function Invoke-RimBuild {
    param([string]$Kind, [string]$Variant, [object]$Identity, [switch]$CheckOnly)

    $info = Get-RimVariant $Variant
    $operation = if ($CheckOnly) { 'check' } else { 'build' }
    $arguments = @(
        $operation, '--locked', '--profile', $Kind,
        '--target-dir', (Join-Path $global:RimRoot "target/variants/$Variant")
    )
    if ($info.Features.Count -gt 0) { $arguments += @('--features', ($info.Features -join ',')) }

    Write-Host "  [RUN] cargo $operation $Variant/$Kind" -ForegroundColor Cyan
    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    $code = Invoke-RimCargo -Arguments $arguments
    if ($code -ne 0) {
        return (New-RimResult -ExitCode $code -Failed 1 -Output @("cargo $operation failed for $Variant/$Kind (exit $code)"))
    }
    $lines = [System.Collections.Generic.List[string]]::new()
    $lines.Add("$Variant/$Kind | cargo $operation passed in $(Format-Duration $watch.Elapsed.TotalMilliseconds)")
    if (-not $CheckOnly -and $Kind -ceq 'release') {
        $path = Publish-RimBuild -Variant $Variant -Identity $Identity
        $lines.Add("  published $path ($((Get-Item -LiteralPath $path).Length) bytes)")
    }
    return (New-RimResult -Passed 1 -Output $lines.ToArray())
}

# The build and check commands: one identity for every selected variant.
# Only a release build takes a new patch number.
function Invoke-RimBuildCommand {
    param([string[]]$Arguments = @(), [switch]$CheckOnly)

    $lock = $null
    try {
        $options = Read-RimBuildOptions $Arguments
        if ($options.Remaining.Count -gt 1 -or
            ($options.Remaining.Count -eq 1 -and $options.Remaining[0] -cnotin 'dev', 'release')) {
            return (New-RimResult -ExitCode 2 -Output @(
                'Usage: build|check [dev|release] [--variant=gui|console|all] [--assign=NAME] [--ignore-increment]'
            ))
        }
        if ($CheckOnly -and $options.Assign) { throw 'check cannot assign a version.' }
        $kind = if ($options.Remaining.Count) { $options.Remaining[0] } else { 'dev' }

        $audit = Invoke-RimAudit
        if ($audit.ExitCode -ne 0) { return $audit }

        $lock = Enter-RimBuildLock
        $keep = [bool]$CheckOnly -or $options.IgnoreIncrement -or $kind -cne 'release'
        $identity = Prepare-RimVersion -Assign $options.Assign -IgnoreIncrement:$keep
        Write-Host "Rimprobe $($identity.Version) | $($identity.Label)" -ForegroundColor DarkGray

        $variants = if ($options.Variant -ceq 'all') { @(Get-RimVariantNames) } else { @($options.Variant) }
        $output = [System.Collections.Generic.List[string]]::new()
        $output.Add("Rimprobe $($identity.Version) | $($identity.Label)")
        $passed = 0
        foreach ($variant in $variants) {
            $build = Invoke-RimBuild -Kind $kind -Variant $variant -Identity $identity -CheckOnly:$CheckOnly
            foreach ($line in $build.Output) { $output.Add($line) }
            $passed += $build.Passed
            if ($build.ExitCode -ne 0) {
                return (New-RimResult -ExitCode $build.ExitCode -Passed $passed -Failed 1 -Output $output.ToArray())
            }
        }
        return (New-RimResult -Passed $passed -Output $output.ToArray())
    } catch {
        return (New-RimResult -ExitCode 1 -Output @($_.Exception.Message))
    } finally {
        if ($null -ne $lock) { $lock.Dispose() }
    }
}

function Invoke-RimCargoTest {
    Write-Host '  [RUN] cargo test' -ForegroundColor Cyan
    $code = Invoke-RimCargo -Arguments @('test', '--locked')
    if ($code -ne 0) { return (New-RimResult -ExitCode $code -Failed 1 -Output @("cargo test failed (exit $code)")) }
    return (New-RimResult -Passed 1 -Output @('cargo test passed.'))
}