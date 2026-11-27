$ErrorActionPreference = 'SilentlyContinue'
$target = if ($args.Count -gt 0) { $args[0] } else { '1.1.1.1' }
try {
    $p = Test-Connection -ComputerName $target -Count 1 -ErrorAction Stop
    $ms = [int]$p.ResponseTime
    $state = if ($ms -lt 45) { 'ok' } elseif ($ms -lt 110) { 'warn' } else { 'danger' }
    @{ primary = "Ping ${ms}ms"; secondary = $target; progress = [math]::Min(1.0, $ms / 200.0); state = $state; tooltip = "ICMP RTT to $target: ${ms} ms" } | ConvertTo-Json -Compress
} catch {
    @{ primary = 'Ping: Down'; secondary = $target; state = 'danger'; tooltip = "Unreachable: $target" } | ConvertTo-Json -Compress
}
