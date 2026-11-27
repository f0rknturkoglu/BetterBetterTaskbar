$ErrorActionPreference = 'SilentlyContinue'
try {
    $containers = & docker ps -q 2>$null
    $n = @($containers | Where-Object { $_ }).Count
    $names = (& docker ps --format '{{.Names}} ({{.Status}})' 2>$null) -join "`n"
    @{ primary = "Docker: $n"; secondary = if ($n -eq 1) { '1 running' } else { "$n running" }; state = if ($n -gt 0) { 'ok' } else { 'warn' }; tooltip = if ($names) { $names } else { 'No active containers' } } | ConvertTo-Json -Compress
} catch {
    @{ primary = 'Docker: off'; secondary = 'Daemon idle'; state = 'warn' } | ConvertTo-Json -Compress
}
