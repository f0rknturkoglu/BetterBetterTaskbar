$ErrorActionPreference = 'SilentlyContinue'
# Set $env:GMAIL_FEED_PASS or OAuth access token in $env:GMAIL_ACCESS_TOKEN.
$tok = $env:GMAIL_ACCESS_TOKEN
if (-not $tok) {
    @{ primary = 'Mail'; secondary = 'Set GMAIL_ACCESS_TOKEN'; state = 'warn'; tooltip = 'Set a Gmail readonly token in GMAIL_ACCESS_TOKEN' } | ConvertTo-Json -Compress
    exit 0
}
try {
    $hdr = @{ Authorization = "Bearer $tok" }
    $res = Invoke-RestMethod -Uri 'https://gmail.googleapis.com/gmail/v1/users/me/labels/INBOX' -Headers $hdr -TimeoutSec 5
    $n = [int]$res.messagesUnread
    $state = if ($n -gt 0) { 'warn' } else { 'ok' }
    @{ primary = "Mail: $n"; secondary = 'Inbox unread'; state = $state; tooltip = "Unread messages in INBOX: $n" } | ConvertTo-Json -Compress
} catch {
    @{ primary = 'Mail Err'; secondary = 'Token expired'; state = 'danger' } | ConvertTo-Json -Compress
}
