#Requires -Version 7.3
# User aliases and the startup line, kept in .rimproberc beside the project.

function Get-RimConfigPath {
    Join-Path $global:RimRoot '.rimproberc'
}

function Import-RimConfig {
    $config = @{ Aliases = @{}; Startup = '' }
    $path = Get-RimConfigPath
    if (-not (Test-Path -LiteralPath $path)) { return $config }
    foreach ($raw in Get-Content -LiteralPath $path) {
        $line = $raw.Trim()
        if (-not $line -or $line.StartsWith('#')) { continue }
        if ($line -match '^alias\s+([^\s=]+)\s*=\s*(.+)$') {
            $config.Aliases[$Matches[1].ToLower()] = $Matches[2].Trim()
        } elseif ($line -match '^startup\s*=\s*(.+)$') {
            $config.Startup = $Matches[1].Trim()
        }
    }
    return $config
}

# Rewrites the alias line of a name; without an expansion the line is removed.
function Set-RimUserAlias {
    param([string]$Name, [string]$Expansion = '')
    $path = Get-RimConfigPath
    $name = $Name.ToLower()
    $pattern = '^\s*alias\s+' + [regex]::Escape($name) + '\s*='
    $lines = if (Test-Path -LiteralPath $path) { @(Get-Content -LiteralPath $path) } else { @() }
    $kept = @($lines | Where-Object { $_ -notmatch $pattern })
    if ($Expansion) { $kept += "alias $name = $Expansion" }
    Set-Content -LiteralPath $path -Value $kept -Encoding ascii
}