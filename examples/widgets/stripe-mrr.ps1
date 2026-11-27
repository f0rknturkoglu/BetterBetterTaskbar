$ErrorActionPreference = 'SilentlyContinue'
# Set $env:STRIPE_API_KEY (restricted read-only key) in Windows User Environment Variables.
$key = $env:STRIPE_API_KEY
if (-not $key) {
    @{ primary = 'Stripe'; secondary = 'Set STRIPE_API_KEY'; state = 'warn'; tooltip = 'Export a restricted Stripe read-only key as STRIPE_API_KEY' } | ConvertTo-Json -Compress
    exit 0
}
try {
    $hdr = @{ Authorization = "Bearer $key" }
    $bal = Invoke-RestMethod -Uri 'https://api.stripe.com/v1/balance' -Headers $hdr -TimeoutSec 5
    $avail = $bal.available[0]
    $amt = [math]::Round(($avail.amount / 100.0), 0)
    $cur = $avail.currency.ToUpperInvariant()
    @{ primary = "$cur $amt"; secondary = 'Stripe Balance'; state = 'ok'; tooltip = "Available: $amt $cur" } | ConvertTo-Json -Compress
} catch {
    @{ primary = 'Stripe Err'; secondary = 'API error'; state = 'danger' } | ConvertTo-Json -Compress
}
