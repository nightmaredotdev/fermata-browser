# Sums Fermata and every WebView2 process it started. Usage:
#   powershell -ExecutionPolicy Bypass -File scripts\measure.ps1          (once)
#   powershell -ExecutionPolicy Bypass -File scripts\measure.ps1 -Watch   (every 2 s)
param([switch]$Watch)

function Measure-Fermata {
    $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, Name, CommandLine, CreationDate
    $root = $all | Where-Object Name -eq 'fermata.exe' | Select-Object -First 1
    if (-not $root) { Write-Host 'Fermata is not running.'; return }
    $ids = [System.Collections.Generic.HashSet[uint32]]::new()
    [void]$ids.Add($root.ProcessId)
    $born = @{}; foreach ($p in $all) { $born[$p.ProcessId] = $p.CreationDate }
    do {
        $added = $false
        foreach ($p in $all) {
            # A child starts after its parent; an older process only reuses a dead parent's PID.
            if (-not $ids.Contains($p.ProcessId) -and $ids.Contains($p.ParentProcessId) -and $p.CreationDate -ge $born[$p.ParentProcessId]) { [void]$ids.Add($p.ProcessId); $added = $true }
        }
    } while ($added)

    $rows = foreach ($id in $ids) {
        $proc = Get-Process -Id $id -ErrorAction SilentlyContinue
        if (-not $proc) { continue }
        $cmd = ($all | Where-Object ProcessId -eq $id).CommandLine
        $kind = if ($proc.Name -eq 'fermata') { 'Fermata' }
                elseif ($cmd -match '--utility-sub-type=(\w+)\.mojom\.(\w+)') { "utility: $($Matches[2])" }
                elseif ($cmd -match '--type=([\w-]+)') { $Matches[1] } else { 'webview2 manager' }
        [pscustomobject]@{
            PID = $id; Kind = $kind
            'Private MB' = [math]::Round($proc.PrivateMemorySize64 / 1MB, 1)
            'Working MB' = [math]::Round($proc.WorkingSet64 / 1MB, 1)
            'CPU s' = [math]::Round($proc.TotalProcessorTime.TotalSeconds, 1)
        }
    }
    $rows | Sort-Object 'Private MB' -Descending | Format-Table -AutoSize | Out-String | Write-Host
    $sum = { param($c) [math]::Round(($rows | Measure-Object $c -Sum).Sum, 1) }
    Write-Host ("Total: {0} processes, {1} MB private, {2} MB working set, {3} s CPU" -f $rows.Count, (& $sum 'Private MB'), (& $sum 'Working MB'), (& $sum 'CPU s'))
    Write-Host 'Private MB is the honest total; working sets double-count shared pages.'
}

if ($Watch) { while ($true) { Clear-Host; Measure-Fermata; Start-Sleep 2 } } else { Measure-Fermata }
