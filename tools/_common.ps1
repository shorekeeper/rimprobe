#Requires -Version 7.3
# Shared display and source-count helpers.

function Format-Duration {
    param([double]$Ms)
    if ($Ms -lt 1000) { return "$([math]::Round($Ms))ms" }
    if ($Ms -lt 60000) { return "$([math]::Round($Ms / 1000, 1))s" }
    $minutes = [math]::Floor($Ms / 60000)
    return "${minutes}m $([math]::Round(($Ms % 60000) / 1000, 1))s"
}

function Get-RsFileStats {
    $files = @(Get-ChildItem -LiteralPath (Join-Path $global:RimRoot 'src') -Recurse -File -Filter '*.rs')
    $lines = 0
    $bytes = 0
    foreach ($file in $files) {
        $bytes += $file.Length
        $lines += [regex]::Matches([System.IO.File]::ReadAllText($file.FullName), "`n").Count
    }
    return [pscustomobject]@{ Files = $files.Count; Lines = $lines; Bytes = $bytes }
}