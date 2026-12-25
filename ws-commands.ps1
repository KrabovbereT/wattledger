# Тест WS-команд: snapshot, history, get_config, set_config.
$ws = [System.Net.WebSockets.ClientWebSocket]::new()
$cts = [System.Threading.CancellationToken]::None
function Receive-Json {
    $sb = [System.Text.StringBuilder]::new()
    do {
        $seg = New-Object byte[] 65536
        $task = $ws.ReceiveAsync([Array]$seg, $cts)
        if (-not $task.Wait(6000)) { return $null }
        $res = $task.Result
        if ($res.MessageType -eq [System.Net.WebSockets.WebSocketMessageType]::Close) { return $null }
        $sb.Append([System.Text.Encoding]::UTF8.GetString($seg, 0, $res.Count)) | Out-Null
    } while (-not $res.EndOfMessage)
    return $sb.ToString()
}
function Send-Cmd($obj) {
    $bytes = [System.Text.Encoding]::UTF8.GetBytes((($obj | ConvertTo-Json -Compress -Depth 6)))
    $ws.SendAsync([Array]$bytes, [System.Net.WebSockets.WebSocketMessageType]::Text, [bool]$true, $cts).Wait()
}
try {
    $ws.ConnectAsync([Uri]"ws://127.0.0.1:8765", $cts).Wait()
    "CONNECTED state=$($ws.State)"

    # 1. Снимок
    $snap = Receive-Json
    $j = $snap | ConvertFrom-Json
    "SNAP ac_w=$($j.ac_w) dc_w=$($j.dc_w) kwh_total=$($j.kwh_total) day_rub=$($j.day_rub) gpu_source=$($j.gpu_source)"

    # 2. history 24 часа, 12 корзин
    Send-Cmd @{ cmd = "history"; hours = 24; buckets = 12 }
    for ($i = 0; $i -lt 10; $i++) {
        $m = Receive-Json
        if (-not $m) { break }
        $j = $m | ConvertFrom-Json
        if ($j.type -eq "history") {
            "HISTORY n=$($j.buckets.Count) first_ac=$($j.buckets[0].ac_w) last_ac=$($j.buckets[-1].ac_w) sum_kwh=$(([math]::Round(($j.buckets | Measure-Object kwh -Sum).Sum,4)))"
            break
        }
    }

    # 3. get_config
    Send-Cmd @{ cmd = "get_config" }
    for ($i = 0; $i -lt 10; $i++) {
        $m = Receive-Json
        if (-not $m) { break }
        $j = $m | ConvertFrom-Json
        if ($j.type -eq "config") {
            "CONFIG tariff=$($j.settings.tariff_single_rub_per_kwh) psu=$($j.settings.psu_efficiency_pct) poll=$($j.settings.poll_interval_ms) mode=$($j.settings.tariff_mode)"
            break
        }
    }

    # 4. set_config: ставим poll_interval_ms = 1000 (значение по умолчанию, безопасно)
    Send-Cmd @{ cmd = "set_config"; settings = @{ poll_interval_ms = "1000" } }
    for ($i = 0; $i -lt 10; $i++) {
        $m = Receive-Json
        if (-not $m) { break }
        $j = $m | ConvertFrom-Json
        if ($j.type -eq "config_applied") {
            "APPLIED n=$($j.applied)"
            break
        }
    }
    "DONE"
} catch {
    "ERROR: $($_.Exception.Message)"
} finally {
    if ($ws.State -ne [System.Net.WebSockets.WebSocketState]::Closed) { $ws.Dispose() }
}
