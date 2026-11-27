$ErrorActionPreference = 'SilentlyContinue'
try {
    $prs = & gh search prs --review-requested=@me --state=open --json title,repository 2>$null | ConvertFrom-Json
    $n = @($prs).Count
    $state = if ($n -gt 0) { 'warn' } else { 'ok' }
    $top = if ($n -gt 0) { ($prs | Select-Object -First 3 | ForEach-Object { "$($_.repository.name): $($_.title)" }) -join "`n" } else { 'No pending reviews' }
    @{ primary = "PRs: $n"; secondary = "Review queue"; state = $state; tooltip = $top } | ConvertTo-Json -Compress
} catch {
    @{ primary = 'PRs: ?'; secondary = 'gh CLI n/a'; state = 'warn' } | ConvertTo-Json -Compress
}
