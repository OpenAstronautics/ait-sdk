param(
    [Parameter(Mandatory)][ValidateSet('Snapshot','Check')][string] $Mode,
    [int] $RootPid,
    [string] $RootPath,
    [int] $Port,
    [string] $RecordsBase64
)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

function Get-StartTicks($Row) {
    $Row.CreationDate.ToUniversalTime().Ticks
}
function Convert-Identity($Row) {
    [ordered]@{
        pid = [int] $Row.ProcessId
        parentPid = [int] $Row.ParentProcessId
        startTicks = (Get-StartTicks $Row).ToString()
        path = [string] $Row.ExecutablePath
    }
}

$rows = @(Get-CimInstance -ClassName Win32_Process -Property ProcessId,ParentProcessId,CreationDate,ExecutablePath)
$byId = @{}
foreach ($row in $rows) { $byId[[int] $row.ProcessId] = $row }

if ($Mode -eq 'Check') {
    if (!$RecordsBase64) { throw 'Check requires previously captured identities.' }
    $records = @([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($RecordsBase64)) | ConvertFrom-Json)
    $checked = foreach ($identity in $records) {
        $next = $byId[[int] $identity.pid]
        $state = 'EXITED'
        if ($next) {
            if (!$next.CreationDate) {
                $state = 'UNVERIFIED'
            } elseif ((Get-StartTicks $next).ToString() -ceq $identity.startTicks) {
                if (!$identity.path -or !$next.ExecutablePath -or $next.ExecutablePath -ine $identity.path) {
                    $state = 'UNVERIFIED'
                } else {
                    $state = 'ALIVE'
                }
            }
        }
        [ordered]@{ pid = $identity.pid; startTicks = $identity.startTicks; state = $state }
    }
    ConvertTo-Json -InputObject @($checked) -Depth 5 -Compress
    return
}

if ($RootPid -le 0 -or $RootPath -notmatch '^[A-Za-z]:\\') { throw 'Snapshot requires a local executable and positive root PID.' }
$root = $byId[$RootPid]
if (!$root) {
    ConvertTo-Json -InputObject @{ found = $false; processes = @(); portOwner = $null } -Compress
    return
}
if (!$root.CreationDate -or !$root.ExecutablePath -or $root.ExecutablePath -ine $RootPath) {
    throw 'Root image could not be bound to the supplied executable.'
}
$children = @{}
foreach ($row in $rows) {
    $parentId = [int] $row.ParentProcessId
    if (!$children.ContainsKey($parentId)) { $children[$parentId] = [Collections.Generic.List[object]]::new() }
    $children[$parentId].Add($row)
}
$owned = [Collections.Generic.HashSet[int]]::new()
$queue = [Collections.Generic.Queue[object]]::new()
$queue.Enqueue($root)
$sample = while ($queue.Count) {
    $entry = $queue.Dequeue()
    if (!$owned.Add([int] $entry.ProcessId)) { continue }
    $record = Convert-Identity $entry
    $record['workingSetBytes'] = $null
    $record['privateBytes'] = $null
    $record['cpuMs'] = $null
    $proc = Get-Process -Id $record.pid -ErrorAction SilentlyContinue
    if ($proc) {
        try {
            $distance = [Math]::Abs($proc.StartTime.ToUniversalTime().Ticks - [long] $record.startTicks)
            if (!$proc.HasExited -and $distance -le 10000) {
                $record['workingSetBytes'] = $proc.WorkingSet64
                $record['privateBytes'] = $proc.PrivateMemorySize64
                $record['cpuMs'] = $proc.TotalProcessorTime.TotalMilliseconds
            }
        } catch [System.ComponentModel.Win32Exception] {
            # Observer could not access a metric before the child exited.
        } catch [System.InvalidOperationException] {
            # Preserve the identity while leaving unavailable metrics unset.
        } finally { $proc.Dispose() }
    }
    $record
    foreach ($child in $children[[int] $entry.ProcessId]) {
        if ($child.CreationDate -and (Get-StartTicks $child) -ge (Get-StartTicks $entry)) { $queue.Enqueue($child) }
    }
}
$portOwner = $null
if ($Port -gt 0) {
    $listeners = @(Get-NetTCPConnection -LocalAddress '127.0.0.1' -LocalPort $Port -State Listen -ErrorAction SilentlyContinue)
    if ($listeners.Count -eq 1 -and $owned.Contains([int] $listeners[0].OwningProcess)) {
        $portOwner = [int] $listeners[0].OwningProcess
    }
}
ConvertTo-Json -InputObject @{ found = $true; processes = @($sample); portOwner = $portOwner } -Depth 6 -Compress
