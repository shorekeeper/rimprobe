#Requires -Version 7.3
# Build identity: version.json, and the package version that follows it.
#
# A version is 0.MINOR.PATCH with an optional name. Assigning a name starts
# the next minor version at patch nought; every other release build takes
# the next patch number. The number is reserved before compilation, so a
# failed build keeps it. Each number fits one word of the version resource.

function Read-RimVersion {
    $path = Join-Path $global:RimRoot 'version.json'
    $state = [System.IO.File]::ReadAllText($path) | ConvertFrom-Json
    if ($state.schema -ne 1 -or $state.major -ne 0 -or
        $state.minor -lt 1 -or $state.minor -gt 9999 -or
        $state.patch -lt 0 -or $state.patch -gt 65535) {
        throw 'Invalid version state in version.json.'
    }
    Assert-RimVersionName -Name ([string]$state.name) -AllowEmpty
    return $state
}

function Assert-RimVersionName {
    param([string]$Name, [switch]$AllowEmpty)

    if (-not $Name -and $AllowEmpty) { return }
    if ($Name.Length -gt 16 -or $Name -notmatch '^[A-Za-z0-9][A-Za-z0-9 ._-]*$' -or $Name -cne $Name.Trim()) {
        throw 'Version names take 1..16 ASCII letters, digits, spaces, dots, underscores, or hyphens.'
    }
}

function Get-RimVersionText {
    param([object]$State)

    $version = "$($State.major).$($State.minor).$($State.patch)"
    $label = if ($State.name) { "Build $($State.name).$($State.patch)" } else { "Ver $version" }
    return [pscustomobject]@{ Version = $version; Label = $label }
}

function Step-RimVersion {
    param([object]$State, [string]$Assign = '', [switch]$IgnoreIncrement)

    $next = [pscustomobject]@{
        schema = 1; major = 0
        minor = [int]$State.minor; patch = [int]$State.patch; name = [string]$State.name
    }
    if ($Assign) {
        Assert-RimVersionName $Assign
        if ($next.minor -eq 9999) { throw 'Minor version limit reached.' }
        $next.minor++
        $next.patch = 0
        $next.name = $Assign
    } elseif (-not $IgnoreIncrement) {
        if ($next.patch -eq 65535) { throw 'Patch version limit reached; assign a new name.' }
        $next.patch++
    }
    return $next
}

# Held for the length of a build, so two builds do not reserve one number.
function Enter-RimBuildLock {
    $directory = Join-Path $global:RimRoot 'target'
    $null = New-Item -ItemType Directory -Path $directory -Force
    try {
        return [System.IO.File]::Open(
            (Join-Path $directory 'version.lock'), [System.IO.FileMode]::OpenOrCreate,
            [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None
        )
    } catch {
        throw 'Another build or version assignment is active.'
    }
}

function Write-RimAtomicText {
    param([string]$Path, [string]$Text)

    $temporary = "$Path.$PID.tmp"
    try {
        [System.IO.File]::WriteAllText($temporary, $Text, [System.Text.UTF8Encoding]::new($false))
        [System.IO.File]::Move($temporary, $Path, $true)
    } finally {
        if (Test-Path -LiteralPath $temporary) { Remove-Item -LiteralPath $temporary -Force }
    }
}

# The text of Cargo.toml, or with -Lock of Cargo.lock, with the version of
# the package replaced. Nothing else in the text changes.
function Edit-RimPackageVersion {
    param([string]$Text, [string]$Version, [switch]$Lock)

    $pattern = if ($Lock) { '(name = "rimprobe"\r?\nversion = ")[^"]*(")' }
               else { '(?ms)(^\[package\].*?^version\s*=\s*")[^"]*(")' }
    $regex = [regex]::new($pattern)
    if (-not $regex.IsMatch($Text)) { throw 'The package version was not found.' }
    return $regex.Replace($Text, ('${1}' + $Version + '${2}'), 1)
}

# Reserves the identity of a build and writes it to version.json,
# Cargo.toml and Cargo.lock. A file that already states it is left alone.
function Prepare-RimVersion {
    param([string]$Assign = '', [switch]$IgnoreIncrement)

    $state = Step-RimVersion (Read-RimVersion) -Assign $Assign -IgnoreIncrement:$IgnoreIncrement
    $text = Get-RimVersionText $state
    $json = (ConvertTo-Json -InputObject $state) + "`n"
    $path = Join-Path $global:RimRoot 'version.json'
    if ([System.IO.File]::ReadAllText($path) -cne $json) { Write-RimAtomicText -Path $path -Text $json }

    foreach ($file in @(@{ Name = 'Cargo.toml'; Lock = $false }, @{ Name = 'Cargo.lock'; Lock = $true })) {
        $path = Join-Path $global:RimRoot $file.Name
        if (-not (Test-Path -LiteralPath $path)) { continue }
        $old = [System.IO.File]::ReadAllText($path)
        $new = Edit-RimPackageVersion -Text $old -Version $text.Version -Lock:$file.Lock
        if ($new -cne $old) { Write-RimAtomicText -Path $path -Text $new }
    }
    return $text
}

# Splits build arguments into the version options, the variant and the rest.
function Read-RimBuildOptions {
    param([string[]]$Arguments = @(), [string]$DefaultVariant = 'gui')

    $remaining = [System.Collections.Generic.List[string]]::new()
    $assign = ''
    $ignore = $false
    $variant = ''
    for ($index = 0; $index -lt $Arguments.Count; $index++) {
        $value = $Arguments[$index]
        if ($value -eq '--ignore-increment') {
            $ignore = $true
        } elseif ($value -eq '--assign' -or $value.StartsWith('--assign=')) {
            if ($assign) { throw 'Only one --assign is allowed.' }
            if ($value -eq '--assign') {
                $index++
                if ($index -ge $Arguments.Count) { throw '--assign requires a name.' }
                $assign = $Arguments[$index]
            } else { $assign = $value.Substring(9) }
            Assert-RimVersionName $assign
        } elseif ($value -eq '--variant' -or $value.StartsWith('--variant=')) {
            if ($variant) { throw 'Only one --variant is allowed.' }
            if ($value -eq '--variant') {
                $index++
                if ($index -ge $Arguments.Count) { throw '--variant requires a name.' }
                $variant = $Arguments[$index]
            } else { $variant = $value.Substring(10) }
            if ($variant -cne 'all' -and $variant -cnotin @(Get-RimVariantNames)) {
                throw "Variant must be all or one of: $(@(Get-RimVariantNames) -join ', ')."
            }
        } elseif ($value.StartsWith('--')) {
            throw "Unknown build option: $value"
        } else {
            $remaining.Add($value)
        }
    }
    return [pscustomobject]@{
        Assign = $assign; IgnoreIncrement = $ignore; Remaining = $remaining.ToArray()
        Variant = if ($variant) { $variant } else { $DefaultVariant }
    }
}

function Invoke-RimAssign {
    param([string[]]$Arguments)

    if ($Arguments.Count -ne 1) { return (New-RimResult -ExitCode 2 -Output @('Usage: assign NAME')) }
    $lock = $null
    try {
        Assert-RimVersionName $Arguments[0]
        $lock = Enter-RimBuildLock
        $identity = Prepare-RimVersion -Assign $Arguments[0]
        return (New-RimResult -Output @("$($identity.Version) | $($identity.Label)", 'No compilation was performed.'))
    } catch {
        return (New-RimResult -ExitCode 1 -Output @($_.Exception.Message))
    } finally {
        if ($null -ne $lock) { $lock.Dispose() }
    }
}

function Invoke-RimVersionTests {
    $passed = 0
    $failures = [System.Collections.Generic.List[string]]::new()
    $cases = [ordered]@{
        'Patch increment' = {
            $next = Step-RimVersion ([pscustomobject]@{ minor = 1; patch = 4; name = '' })
            $next.minor -eq 1 -and $next.patch -eq 5 -and (Get-RimVersionText $next).Label -ceq 'Ver 0.1.5'
        }
        'Assignment resets patch' = {
            $next = Step-RimVersion ([pscustomobject]@{ minor = 1; patch = 4; name = '' }) -Assign Pin
            $next.minor -eq 2 -and $next.patch -eq 0 -and (Get-RimVersionText $next).Label -ceq 'Build Pin.0'
        }
        'Explicit no increment' = {
            (Step-RimVersion ([pscustomobject]@{ minor = 2; patch = 7; name = 'Pin' }) -IgnoreIncrement).patch -eq 7
        }
        'Name validation' = {
            try { Assert-RimVersionName 'Bad"Name'; $false } catch { $true }
        }
        'Option parsing' = {
            $options = Read-RimBuildOptions @('--assign=Pin', '--ignore-increment', 'release', '--variant=all')
            $options.Assign -ceq 'Pin' -and $options.IgnoreIncrement -and $options.Variant -ceq 'all' -and
                $options.Remaining.Count -eq 1 -and $options.Remaining[0] -ceq 'release'
        }
        'Unknown variant is rejected' = {
            try { $null = Read-RimBuildOptions @('--variant=unknown'); $false } catch { $true }
        }
        'Package version is replaced in the manifest and the lock' = {
            $manifest = "[package]`nname = `"rimprobe`"`nversion = `"0.1.0`"`nedition = `"2021`"`n"
            $lock = "version = 4`r`n`r`n[[package]]`r`nname = `"rimprobe`"`r`nversion = `"0.1.0`"`r`n"
            (Edit-RimPackageVersion $manifest '0.2.7') -ceq $manifest.Replace('0.1.0', '0.2.7') -and
                (Edit-RimPackageVersion $lock '0.2.7' -Lock) -ceq $lock.Replace('"0.1.0"', '"0.2.7"')
        }
    }
    foreach ($name in $cases.Keys) {
        try {
            if (& $cases[$name]) { $passed++ } else { $failures.Add("FAIL: $name") }
        } catch { $failures.Add("FAIL: $name; $($_.Exception.Message)") }
    }
    return (New-RimResult -ExitCode ([int]($failures.Count -gt 0)) -Passed $passed `
        -Failed $failures.Count -Output $failures.ToArray())
}