using System.Globalization;
using System.Text.Json;
using WattLedger.Core;
using WattLedger.Service;

/// <summary>
/// Точка входа службы WattLedger.
/// Запускает SQLite-хранилище, WebSocket-сервер (127.0.0.1:8765) и цикл опроса сенсоров (1 с).
/// Работает как Windows-служба (без консоли).
/// </summary>
sealed class Program : IDisposable
{
    const int Port = 8765;
    const double PsuEffPct = 90.0;
    const double BoardW = 35.0;
    const double ExtW = 45.0;
    const double RamWBase = 3.0; // базовое значение, если сенсоры недоступны

    readonly Storage db;
    readonly WsServer ws;
    readonly LhmSource lhm;
    readonly AdlCollector adl;
    readonly JsonSerializerOptions jsonOpts;
    bool running = true;

    Program()
    {
        // Пути и инициализация БД
        Paths.EnsureDirs();
        db = Storage.Open(Paths.DbPath());

        // Загрузка настроек по умолчанию
        foreach (var (key, value) in Storage.DefaultSettings())
        {
            if (db.GetSetting(key) == null)
                db.SetSetting(key, value);
        }

        // Инициализация сенсоров
        lhm = new LhmSource();
        adl = new AdlCollector();

        // WebSocket-сервер
        ws = new WsServer(Port);
        ws.PublishMs = 1000;
        ws.OnCommand = HandleCommand;

        // JSON-опции
        jsonOpts = new JsonSerializerOptions
        {
            WriteIndented = false,
            PropertyNamingPolicy = null,
        };

        ws.Start();
    }

    /// <summary>Обработка команд от клиента.</summary>
    string? HandleCommand(string cmdJson)
    {
        try
        {
            using var doc = JsonDocument.Parse(cmdJson);
            var root = doc.RootElement;
            
            // Поддержка форматов: {"cmd":"..."} и {"type":"..."}
            string type = "";
            if (root.TryGetProperty("cmd", out var cmdProp) && cmdProp.ValueKind == JsonValueKind.String)
                type = cmdProp.GetString()!;
            else if (root.TryGetProperty("type", out var typeProp) && typeProp.ValueKind == JsonValueKind.String)
                type = typeProp.GetString()!;
            
            if (string.IsNullOrEmpty(type))
                return null;

            string? result = type switch
            {
                "settings_get" => SerializeSettings(),
                "settings_set" => HandleSettingsSet(root),
                "history" => HandleHistory(root),
                "compact" => HandleCompact(),
                "clear_history" => HandleClearHistory(),
                "totals" => HandleTotals(root),
                "status" => HandleStatus(),
                _ => null,
            };
            
            if (result == null)
                return JsonSerializer.Serialize(new { ok = false, cmd = type, error = "unknown command" }, jsonOpts);
            
            // Обёртка ответа: {"ok":true,"cmd":"...","data":...}
            return JsonSerializer.Serialize(new { ok = true, cmd = type, data = JsonDocument.Parse(result).RootElement }, jsonOpts);
        }
        catch (Exception ex)
        {
            return JsonSerializer.Serialize(new { ok = false, error = ex.Message }, jsonOpts);
        }
    }

    string SerializeSettings()
    {
        var obj = new System.Text.Json.Nodes.JsonObject();
        foreach (var (key, value) in db.SettingsAll())
            obj[key] = value;
        return obj.ToJsonString(jsonOpts);
    }

    string HandleSettingsSet(JsonElement root)
    {
        if (root.ValueKind != JsonValueKind.Object) return "{}";
        foreach (var prop in root.EnumerateObject())
        {
            if (prop.Value.ValueKind == JsonValueKind.String)
                db.SetSetting(prop.Name, prop.Value.GetString()!);
        }
        return "{}";
    }

    string HandleHistory(JsonElement root)
    {
        int hours = 24;
        int buckets = 24;
        if (root.TryGetProperty("hours", out var hEl) && hEl.ValueKind == JsonValueKind.Number)
            hours = hEl.GetInt32();
        if (root.TryGetProperty("buckets", out var bEl) && bEl.ValueKind == JsonValueKind.Number)
            buckets = bEl.GetInt32();

        long nowTs = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        int h = (int)Math.Clamp(hours, 1, 168);
        int b = (int)Math.Clamp(buckets, 6, 96);
        var bucketsList = db.HistoryBuckets(nowTs, h, b);
        return JsonSerializer.Serialize(bucketsList, jsonOpts);
    }

    string HandleCompact()
    {
        long nowTs = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        var (ins, ins2) = db.Compact(nowTs, 48);
        return JsonSerializer.Serialize(new { minutes_compacted = ins, hours_compacted = ins2 }, jsonOpts);
    }

    string HandleClearHistory()
    {
        db.ClearHistory();
        return "{}";
    }

    string HandleTotals(JsonElement root)
    {
        string? period = null;
        if (root.TryGetProperty("period", out var p) && p.ValueKind == JsonValueKind.String)
            period = p.GetString();

        if (period == "day")
        {
            var today = Periods.TodayKey();
            var totals = db.DayTotals(today);
            return JsonSerializer.Serialize(new { kwh = totals.Kwh, rub = totals.Rub }, jsonOpts);
        }
        if (period == "month")
        {
            var month = Periods.CurrentMonthKey();
            var totals = db.MonthTotals(month);
            return JsonSerializer.Serialize(new { kwh = totals.Kwh, rub = totals.Rub }, jsonOpts);
        }
        if (period == "year")
        {
            var year = Periods.CurrentYearKey();
            var totals = db.YearTotals(year);
            return JsonSerializer.Serialize(new { kwh = totals.Kwh, rub = totals.Rub }, jsonOpts);
        }
        // По умолчанию — общие итоги
        return JsonSerializer.Serialize(new
        {
            kwh_total = db.TotalKwh(),
            first_ts = db.FirstTs(),
            last_ts = db.LastTs(),
            raw_count = db.CountRaw(),
        }, jsonOpts);
    }

    string HandleStatus()
    {
        var cpu = lhm.Cpu();
        var gpu = lhm.Gpu();
        var adlReading = adl.Read();
        var mem = lhm.HasMemory ? lhm.Memory() : default;
        return JsonSerializer.Serialize(new
        {
            cpu_name = lhm.CpuName,
            cpu_found = lhm.HasCpu,
            cpu_package_w = cpu.PackageW,
            cpu_temp_c = cpu.TempC,
            cpu_load_pct = cpu.LoadPct,
            cpu_freq_ghz = cpu.FreqMhz / 1000.0,
            gpu_name = lhm.GpuName,
            gpu_found = lhm.HasGpu,
            gpu_package_w = gpu.PackageW,
            gpu_temp_c = gpu.CoreTempC,
            gpu_load_pct = gpu.LoadPct,
            gpu_core_mhz = gpu.CoreMhz,
            gpu_mem_mhz = gpu.MemMhz,
            gpu_hot_spot_c = gpu.HotSpotC,
            gpu_mem_temp_c = gpu.MemTempC,
            gpu_volt_v = gpu.VoltV,
            gpu_fan_rpm = gpu.FanRpm,
            adl_status = adl.Status,
            adl_board_w = adlReading?.BoardW ?? 0.0,
            memory_found = lhm.HasMemory,
            memory_detail = lhm.MemoryDetail,
            memory_power_w = mem.TotalPowerW,
            memory_temp_c = mem.TotalTempC,
            memory_channels = mem.Channels,
        }, jsonOpts);
    }

    /// <summary>Построить Telemetry из LHM + ADL.</summary>
    Telemetry BuildSnapshot()
    {
        var cpu = lhm.Cpu();
        var gpu = lhm.Gpu();
        var adlReading = adl.Read();

        // CPU
        var cpuReading = new CpuReading
        {
            PackageW = cpu.PackageW,
            TempC = cpu.TempC,
            LoadPct = cpu.LoadPct,
            FreqGhz = cpu.FreqMhz / 1000.0,
            Source = CpuSource.Smu,
        };

        // GPU
        var gpuReadings = new List<GpuReading>();
        if (lhm.HasGpu)
        {
            double boardW = adlReading?.BoardW ?? gpu.PackageW;
            double tempC = adlReading?.TempC ?? gpu.CoreTempC;
            double loadPct = adlReading?.LoadPct ?? gpu.LoadPct;
            double coreMhz = adlReading?.CoreMhz ?? gpu.CoreMhz;
            double memMhz = adlReading?.MemMhz ?? gpu.MemMhz;
            double voltV = adlReading?.VoltV ?? gpu.VoltV;
            double fanRpm = adlReading?.FanRpm ?? gpu.FanRpm;

            gpuReadings.Add(new GpuReading
            {
                Id = 0,
                BoardW = boardW,
                TempC = tempC,
                LoadPct = loadPct,
                CoreMhz = coreMhz,
                MemMhz = memMhz,
                VoltV = voltV,
                FanRpm = fanRpm,
                Source = GpuSource.Adl2,
            });
        }

        long nowTs = DateTimeOffset.UtcNow.ToUnixTimeSeconds();

        // Память: реальные данные сенсоров или базовое значение
        double ramPower = RamWBase;
        string memoryDetail = "модель DDR4";
        if (lhm.HasMemory)
        {
            var mem = lhm.Memory();
            if (mem.TotalPowerW > 0)
            {
                ramPower = mem.TotalPowerW;
                memoryDetail = mem.Detail;
            }
        }

        var telemetry = new Telemetry
        {
            Ts = nowTs,
            Cpu = cpuReading,
            Gpu = gpuReadings,
            RamW = ramPower,
            DisksW = 0.0,
            NicW = 0.0,
            BoardW = BoardW,
            PsuEff = PsuEffPct / 100.0,
            ExtW = ExtW,
        };
        telemetry.Recalc();

        return telemetry;
    }

    /// <summary>Основной цикл: опрос → расчёт → сохранение → публикация.</summary>
    void RunLoop()
    {
        long lastTs = db.LastTs();
        string? prevDayKey = null;
        string? prevMonthKey = null;
        string? prevYearKey = null;

        while (running)
        {
            try
            {
                var telemetry = BuildSnapshot();
                long ts = telemetry.Ts;

                // Интеграция энергии
                double dtSec = ts - lastTs;
                if (dtSec > 0 && dtSec < 120)
                {
                    var tariff = LoadTariff();
                    var (kwh, rub) = Energy.Integrate(telemetry.AcW, dtSec, ts, tariff);

                    // Вставка в БД
                    var dayKey = Periods.DayKey(ts);
                    var monthKey = Periods.MonthKey(ts);
                    var yearKey = Periods.YearKey(ts);

                    db.InsertSample(new SampleRow(
                        ts, telemetry.Cpu.PackageW, telemetry.GpuW(),
                        telemetry.DcW, telemetry.AcW,
                        tariff.PriceAtMinute(Energy.MinuteOfDay(ts)),
                        rub, kwh, 0));

                    db.SetLastTs(ts);

                    // Закрытие периодов
                    if (prevDayKey != null && Periods.IsNewDay(prevDayKey, ts))
                        db.CloseDay(prevDayKey);
                    if (prevMonthKey != null && Periods.IsNewMonth(prevMonthKey, ts))
                        db.CloseMonth(prevMonthKey);
                    if (prevYearKey != null && Periods.IsNewYear(prevYearKey, ts))
                        db.CloseYear(prevYearKey);

                    prevDayKey = dayKey;
                    prevMonthKey = monthKey;
                    prevYearKey = yearKey;
                }
                else
                {
                    db.SetLastTs(ts);
                }

                // Построение Snapshot для WebSocket
                var tariff2 = LoadTariff();
                var snapshot = new Snapshot
                {
                    Telemetry = telemetry,
                    KwhTotal = 0.0,
                    CpuSource = Snapshot.CpuSourceLabelOf(telemetry),
                    GpuSource = Snapshot.GpuSourceLabelOf(telemetry),
                };

                // Итоги дня
                var dayKey2 = Periods.DayKey(ts);
                if (prevDayKey != null && dayKey2 == prevDayKey)
                {
                    var dayTotals = db.DayTotals(dayKey2);
                    snapshot.DayKwh = dayTotals.Kwh;
                    snapshot.DayRub = dayTotals.Rub;
                }
                else
                {
                    snapshot.DayKwh = 0.0;
                    snapshot.DayRub = 0.0;
                }

                snapshot.PriceRubKwh = tariff2.WeightedPrice();

                // Публикация
                string json = JsonSerializer.Serialize(snapshot, jsonOpts);
                ws.Publish(json);

                lastTs = ts;
            }
            catch (Exception ex)
            {
                var logDir = Paths.LogsDir();
                Directory.CreateDirectory(logDir);
                var logFile = Path.Combine(logDir, $"error-{DateTimeOffset.UtcNow:yyyyMMdd}.log");
                try
                {
                    File.AppendAllText(logFile, $"{DateTimeOffset.UtcNow:O} {ex.Message}\n{ex.StackTrace}\n");
                }
                catch { }
            }

            Thread.Sleep(1000);
        }
    }

    Tariff LoadTariff()
    {
        var tariff = Tariff.Default();
        var mode = db.GetSetting(SettingsKeys.TariffMode);
        if (mode == "zones")
        {
            tariff.Mode = TariffMode.Zones;
            tariff.PriceT1 = double.TryParse(db.GetSetting(SettingsKeys.PriceT1) ?? "", NumberStyles.Float, CultureInfo.InvariantCulture, out var p1) ? p1 : 7.0;
            tariff.PriceT2 = double.TryParse(db.GetSetting(SettingsKeys.PriceT2) ?? "", NumberStyles.Float, CultureInfo.InvariantCulture, out var p2) ? p2 : 5.6;
            tariff.PriceT3 = double.TryParse(db.GetSetting(SettingsKeys.PriceT3) ?? "", NumberStyles.Float, CultureInfo.InvariantCulture, out var p3) ? p3 : 3.4;
        }
        else
        {
            tariff.Mode = TariffMode.Single;
            tariff.SinglePrice = double.TryParse(db.GetSetting(SettingsKeys.TariffSingle) ?? "", NumberStyles.Float, CultureInfo.InvariantCulture, out var sp) ? sp : 5.0;
        }
        return tariff;
    }

    public void Dispose()
    {
        running = false;
        ws.Dispose();
        lhm.Dispose();
        adl.Dispose();
        db.Dispose();
    }

    static void Main()
    {
        using var app = new Program();
        app.RunLoop();
    }
}
