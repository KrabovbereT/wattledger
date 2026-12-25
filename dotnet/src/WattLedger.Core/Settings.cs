namespace WattLedger.Core;

/// <summary>Ключи настроек в таблице settings (порт settings.rs).</summary>
public static class SettingsKeys
{
    public const string TariffSingle = "tariff_single_rub_per_kwh";
    public const string TariffMode = "tariff_mode";
    public const string PriceT1 = "price_t1";
    public const string PriceT2 = "price_t2";
    public const string PriceT3 = "price_t3";
    public const string ZonesSpans = "zones_spans";
    public const string PsuEff = "psu_efficiency_pct";
    public const string BoardW = "board_vrm_fans_w";
    public const string ExtW = "monitor_periphery_w";
    public const string RamWMode = "ram_w_mode";
    public const string RamWManual = "ram_w_manual";
    public const string PollMs = "poll_interval_ms";
    public const string WsAddr = "ws_address";
    public const string RawRetentionH = "raw_retention_hours";
    public const string LastTs = "last_sample_ts";
}

/// <summary>Конфигурация приложения (порт settings.rs).</summary>
public sealed class Config
{
    public Tariff Tariff { get; set; } = Tariff.Default();
    public double PsuEfficiencyPct { get; set; } = 90.0;
    public double BoardVrmFansW { get; set; } = 35.0;
    public double MonitorPeripheryW { get; set; } = 45.0;
    /// "auto" или "manual".
    public string RamWMode { get; set; } = "auto";
    public double RamWManual { get; set; } = 3.0;
    public ulong PollIntervalMs { get; set; } = 1000;
    public string WsAddress { get; set; } = "127.0.0.1:8765";
    public uint RawRetentionHours { get; set; } = 48;

    /// Конфигурация по умолчанию.
    public static Config Default() => new Config();

    /// Проверка значений. null — всё корректно, иначе сообщение об ошибке.
    public string? Validate()
    {
        if (PsuEfficiencyPct < 50.0 || PsuEfficiencyPct > 99.0)
        {
            return "КПД блока питания должен быть в диапазоне 50..99 %";
        }
        if (BoardVrmFansW < 0.0 || BoardVrmFansW > 500.0)
        {
            return "Board/VRM/Fans должен быть 0..500 Вт";
        }
        if (MonitorPeripheryW < 0.0 || MonitorPeripheryW > 1000.0)
        {
            return "Монитор и периферия должны быть 0..1000 Вт";
        }
        if (PollIntervalMs < 200)
        {
            return "Интервал опроса не может быть меньше 200 мс";
        }
        var ws = WsAddress.ToLowerInvariant();
        if (!ws.StartsWith("127.0.0.1:") && !ws.StartsWith("localhost:"))
        {
            return "WebSocket-адрес должен быть только локальным (127.0.0.1)";
        }
        return Tariff.Validate();
    }
}
