$ErrorActionPreference = 'SilentlyContinue'
try {
    $body = '{"query":"query{activeDailyCodingChallengeQuestion{date question{title difficulty}}}"}'
    $res = Invoke-RestMethod -Uri 'https://leetcode.com/graphql' -Method Post -ContentType 'application/json' -Body $body -TimeoutSec 5
    $q = $res.data.activeDailyCodingChallengeQuestion
    @{ primary = "LC Daily"; secondary = "$($q.question.difficulty): $($q.question.title)"; state = 'ok'; tooltip = "$($q.date) - $($q.question.title)" } | ConvertTo-Json -Compress
} catch {
    @{ primary = 'LC Daily'; secondary = 'Offline'; state = 'warn' } | ConvertTo-Json -Compress
}
