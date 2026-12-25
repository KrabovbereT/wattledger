using System.Text.Json.Serialization;
using Microsoft.Data.Sqlite;

namespace WattLedger.Core;

/// <summary>Строка сырых/агрегированных измерений (таблица samples).</summary>
public sealed record SampleRow(
    long Ts, double CpuW, double GpuW, double DcW, double AcW,
    double Tariff, double CostRub, double Kwh, long Gran);

/// <summary>Суммы за период.</summary>
public sealed record Totals(double Kwh, double Rub);

/// <summary>Бucket истории для графика (Serialize: t, ac_w, kwh).</summary>
public sealed class HistoryBucket
{
    [JsonPropertyName("t")] public long T { get; set; }
    [JsonPropertyName("ac_w")] public double AcW { get; set; }
    [JsonPropertyName("kwh")] public double Kwh { get; set; }
}

/// <summary>
/// Хранилище SQLite (порт db.rs): samples, daily, monthly, yearly, settings, meta.
/// </summary>
public sealed class Storage : IDisposable
{
    private readonly SqliteConnection _conn;

    private Storage(SqliteConnection conn)
    {
        _conn = conn;
        InitSchema();
    }

    /// Открыть базу по пути: создать каталог, открыть соединение, инициализировать схему.
    public static Storage Open(string path)
    {
        var dir = Path.GetDirectoryName(path);
        if (!string.IsNullOrEmpty(dir))
        {
            Directory.CreateDirectory(dir);
        }
        var conn = new SqliteConnection($"Data Source={path}");
        conn.Open();
        return new Storage(conn);
    }

    /// Открыть базу по умолчанию (paths::db_path()).
    public static Storage OpenDefault() => Open(Paths.DbPath());

    /// База в памяти (:memory:) с инициализированной схемой.
    public static Storage InMemory()
    {
        var conn = new SqliteConnection("Data Source=:memory:");
        conn.Open();
        return new Storage(conn);
    }

    public void Dispose()
    {
        _conn.Dispose();
    }

    private void InitSchema()
    {
        Exec("PRAGMA journal_mode=WAL;");
        Exec("PRAGMA synchronous=NORMAL;");
        Exec(@"CREATE TABLE IF NOT EXISTS samples (
            ts INTEGER NOT NULL,
            cpu_w REAL NOT NULL,
            gpu_w REAL NOT NULL,
            dc_w REAL NOT NULL,
            ac_w REAL NOT NULL,
            tariff REAL NOT NULL,
            cost_rub REAL NOT NULL,
            kwh REAL NOT NULL DEFAULT 0,
            gran INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (ts, gran)
        );");
        Exec("CREATE INDEX IF NOT EXISTS idx_samples_ts ON samples(ts);");
        Exec("CREATE TABLE IF NOT EXISTS daily (date TEXT PRIMARY KEY, kwh REAL NOT NULL, rub REAL NOT NULL);");
        Exec("CREATE TABLE IF NOT EXISTS monthly (month TEXT PRIMARY KEY, kwh REAL NOT NULL, rub REAL NOT NULL);");
        Exec("CREATE TABLE IF NOT EXISTS yearly (year TEXT PRIMARY KEY, kwh REAL NOT NULL, rub REAL NOT NULL);");
        Exec("CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);");
        Exec("CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);");
    }

    private void Exec(string sql)
    {
        using var cmd = _conn.CreateCommand();
        cmd.CommandText = sql;
        cmd.ExecuteNonQuery();
    }

    /// Вставить одну строку измерений.
    public void InsertSample(SampleRow row) => InsertSamples(new[] { row });

    /// Вставить множество строк в транзакции.
    public void InsertSamples(IEnumerable<SampleRow> rows)
    {
        using var tx = _conn.BeginTransaction();
        foreach (var r in rows)
        {
            using var cmd = _conn.CreateCommand();
            cmd.CommandText =
                "INSERT OR REPLACE INTO samples (ts, cpu_w, gpu_w, dc_w, ac_w, tariff, cost_rub, kwh, gran) " +
                "VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)";
            cmd.Parameters.Add(new SqliteParameter("?1", r.Ts));
            cmd.Parameters.Add(new SqliteParameter("?2", r.CpuW));
            cmd.Parameters.Add(new SqliteParameter("?3", r.GpuW));
            cmd.Parameters.Add(new SqliteParameter("?4", r.DcW));
            cmd.Parameters.Add(new SqliteParameter("?5", r.AcW));
            cmd.Parameters.Add(new SqliteParameter("?6", r.Tariff));
            cmd.Parameters.Add(new SqliteParameter("?7", r.CostRub));
            cmd.Parameters.Add(new SqliteParameter("?8", r.Kwh));
            cmd.Parameters.Add(new SqliteParameter("?9", r.Gran));
            cmd.ExecuteNonQuery();
        }
        tx.Commit();
    }

    /// Последняя метка из meta.last_sample_ts (0, если нет).
    public long LastTs()
    {
        using var cmd = _conn.CreateCommand();
        cmd.CommandText = "SELECT CAST(value AS INTEGER) FROM meta WHERE key='last_sample_ts'";
        var v = cmd.ExecuteScalar();
        if (v is null || v is DBNull) return 0;
        return Convert.ToInt64(v);
    }

    /// Записать meta.last_sample_ts.
    public void SetLastTs(long ts)
    {
        using var cmd = _conn.CreateCommand();
        cmd.CommandText = "INSERT OR REPLACE INTO meta (key, value) VALUES ('last_sample_ts', ?1)";
        cmd.Parameters.Add(new SqliteParameter("?1", ts.ToString(System.Globalization.CultureInfo.InvariantCulture)));
        cmd.ExecuteNonQuery();
    }

    /// Минимальная метка в samples (0, если пусто).
    public long FirstTs()
    {
        using var cmd = _conn.CreateCommand();
        cmd.CommandText = "SELECT MIN(ts) FROM samples";
        var v = cmd.ExecuteScalar();
        if (v is null || v is DBNull) return 0;
        return Convert.ToInt64(v);
    }

    /// Число сырых строк (gran=0).
    public long CountRaw()
    {
        using var cmd = _conn.CreateCommand();
        cmd.CommandText = "SELECT COUNT(*) FROM samples WHERE gran=0";
        return Convert.ToInt64(cmd.ExecuteScalar());
    }

    /// Сумма kWh по всем строкам.
    public double TotalKwh()
    {
        using var cmd = _conn.CreateCommand();
        cmd.CommandText = "SELECT COALESCE(SUM(kwh), 0) FROM samples";
        return Convert.ToDouble(cmd.ExecuteScalar());
    }

    /// Бuckets истории: hours clamp(1,168), buckets clamp(6,96), размер bs=max(hours*3600/buckets,60).
    public List<HistoryBucket> HistoryBuckets(long nowTs, int hours, int buckets)
    {
        long hoursC = Math.Clamp(hours, 1, 168);
        long bucketsC = Math.Clamp(buckets, 6, 96);
        long t0 = nowTs - hoursC * 3600;
        long bs = Math.Max(hoursC * 3600 / bucketsC, 60);
        using var cmd = _conn.CreateCommand();
        cmd.CommandText =
            "SELECT ((ts - ?1) / ?2) * ?2 + ?1 AS b, AVG(ac_w), SUM(kwh) " +
            "FROM samples WHERE ts >= ?1 AND ts < ?3 GROUP BY b ORDER BY b";
        cmd.Parameters.Add(new SqliteParameter("?1", t0));
        cmd.Parameters.Add(new SqliteParameter("?2", bs));
        cmd.Parameters.Add(new SqliteParameter("?3", nowTs + bs));
        var result = new List<HistoryBucket>();
        using var reader = cmd.ExecuteReader();
        while (reader.Read())
        {
            result.Add(new HistoryBucket
            {
                T = reader.GetInt64(0),
                AcW = reader.GetDouble(1),
                Kwh = reader.GetDouble(2),
            });
        }
        return result;
    }

    /// Итоги дня по samples: сутки [local_day_start, +86400).
    public Totals DayTotals(string date)
    {
        long ts = DayStartTsFromKey(date);
        long start = Periods.LocalDayStart(ts);
        long end = start + 86400;
        using var cmd = _conn.CreateCommand();
        cmd.CommandText =
            "SELECT COALESCE(SUM(kwh), 0), COALESCE(SUM(cost_rub), 0) " +
            "FROM samples WHERE ts >= ?1 AND ts < ?2";
        cmd.Parameters.Add(new SqliteParameter("?1", start));
        cmd.Parameters.Add(new SqliteParameter("?2", end));
        using var reader = cmd.ExecuteReader();
        reader.Read();
        return new Totals(reader.GetDouble(0), reader.GetDouble(1));
    }

    /// Итоги месяца из daily (date LIKE "month%").
    public Totals MonthTotals(string month)
    {
        using var cmd = _conn.CreateCommand();
        cmd.CommandText = "SELECT COALESCE(SUM(kwh), 0), COALESCE(SUM(rub), 0) FROM daily WHERE date LIKE ?1";
        cmd.Parameters.Add(new SqliteParameter("?1", $"{month}%"));
        using var reader = cmd.ExecuteReader();
        reader.Read();
        return new Totals(reader.GetDouble(0), reader.GetDouble(1));
    }

    /// Итоги года из daily (date LIKE "year%").
    public Totals YearTotals(string year)
    {
        using var cmd = _conn.CreateCommand();
        cmd.CommandText = "SELECT COALESCE(SUM(kwh), 0), COALESCE(SUM(rub), 0) FROM daily WHERE date LIKE ?1";
        cmd.Parameters.Add(new SqliteParameter("?1", $"{year}%"));
        using var reader = cmd.ExecuteReader();
        reader.Read();
        return new Totals(reader.GetDouble(0), reader.GetDouble(1));
    }

    /// Закрыть день: посчитать итоги по samples → INSERT OR REPLACE daily.
    public void CloseDay(string date)
    {
        var totals = DayTotals(date);
        using var cmd = _conn.CreateCommand();
        cmd.CommandText = "INSERT OR REPLACE INTO daily (date, kwh, rub) VALUES (?1, ?2, ?3)";
        cmd.Parameters.Add(new SqliteParameter("?1", date));
        cmd.Parameters.Add(new SqliteParameter("?2", totals.Kwh));
        cmd.Parameters.Add(new SqliteParameter("?3", totals.Rub));
        cmd.ExecuteNonQuery();
    }

    /// Закрыть месяц: итоги из daily → INSERT OR REPLACE monthly.
    public void CloseMonth(string month)
    {
        var totals = MonthTotals(month);
        using var cmd = _conn.CreateCommand();
        cmd.CommandText = "INSERT OR REPLACE INTO monthly (month, kwh, rub) VALUES (?1, ?2, ?3)";
        cmd.Parameters.Add(new SqliteParameter("?1", month));
        cmd.Parameters.Add(new SqliteParameter("?2", totals.Kwh));
        cmd.Parameters.Add(new SqliteParameter("?3", totals.Rub));
        cmd.ExecuteNonQuery();
    }

    /// Закрыть год: итоги из monthly → INSERT OR REPLACE yearly.
    public void CloseYear(string year)
    {
        using var cmd = _conn.CreateCommand();
        cmd.CommandText = "SELECT COALESCE(SUM(kwh), 0), COALESCE(SUM(rub), 0) FROM monthly WHERE month LIKE ?1";
        cmd.Parameters.Add(new SqliteParameter("?1", $"{year}%"));
        using (var reader = cmd.ExecuteReader())
        {
            reader.Read();
            var totals = new Totals(reader.GetDouble(0), reader.GetDouble(1));
            using var ins = _conn.CreateCommand();
            ins.CommandText = "INSERT OR REPLACE INTO yearly (year, kwh, rub) VALUES (?1, ?2, ?3)";
            ins.Parameters.Add(new SqliteParameter("?1", year));
            ins.Parameters.Add(new SqliteParameter("?2", totals.Kwh));
            ins.Parameters.Add(new SqliteParameter("?3", totals.Rub));
            ins.ExecuteNonQuery();
        }
    }

    /// Перестроить daily/monthly/yearly из samples.
    public void RebuildPeriods()
    {
        using var tx = _conn.BeginTransaction();
        Exec("DELETE FROM daily;");
        Exec("DELETE FROM monthly;");
        Exec("DELETE FROM yearly;");

        var days = new Dictionary<string, (double Kwh, double Rub)>();
        using (var cmd = _conn.CreateCommand())
        {
            cmd.CommandText = "SELECT ts, kwh, cost_rub FROM samples ORDER BY ts";
            using var reader = cmd.ExecuteReader();
            while (reader.Read())
            {
                long ts = reader.GetInt64(0);
                string key = Periods.DayKey(ts);
                var (k, r) = days.TryGetValue(key, out var v) ? v : (0.0, 0.0);
                days[key] = (k + reader.GetDouble(1), r + reader.GetDouble(2));
            }
        }

        foreach (var kv in days.OrderBy(k => k.Key, System.StringComparer.Ordinal))
        {
            using var ins = _conn.CreateCommand();
            ins.CommandText = "INSERT OR REPLACE INTO daily (date, kwh, rub) VALUES (?1, ?2, ?3)";
            ins.Parameters.Add(new SqliteParameter("?1", kv.Key));
            ins.Parameters.Add(new SqliteParameter("?2", kv.Value.Kwh));
            ins.Parameters.Add(new SqliteParameter("?3", kv.Value.Rub));
            ins.ExecuteNonQuery();
        }

        var months = new Dictionary<string, (double Kwh, double Rub)>();
        var years = new Dictionary<string, (double Kwh, double Rub)>();
        using (var cmd = _conn.CreateCommand())
        {
            cmd.CommandText = "SELECT date, kwh, rub FROM daily";
            using var reader = cmd.ExecuteReader();
            while (reader.Read())
            {
                string date = reader.GetString(0);
                string m = date.Length >= 7 ? date.Substring(0, 7) : date;
                string y = date.Length >= 4 ? date.Substring(0, 4) : date;
                var (km, rm) = months.TryGetValue(m, out var vm) ? vm : (0.0, 0.0);
                months[m] = (km + reader.GetDouble(1), rm + reader.GetDouble(2));
                var (ky, ry) = years.TryGetValue(y, out var vy) ? vy : (0.0, 0.0);
                years[y] = (ky + reader.GetDouble(1), ry + reader.GetDouble(2));
            }
        }

        foreach (var kv in months.OrderBy(k => k.Key, System.StringComparer.Ordinal))
        {
            using var ins = _conn.CreateCommand();
            ins.CommandText = "INSERT OR REPLACE INTO monthly (month, kwh, rub) VALUES (?1, ?2, ?3)";
            ins.Parameters.Add(new SqliteParameter("?1", kv.Key));
            ins.Parameters.Add(new SqliteParameter("?2", kv.Value.Kwh));
            ins.Parameters.Add(new SqliteParameter("?3", kv.Value.Rub));
            ins.ExecuteNonQuery();
        }
        foreach (var kv in years.OrderBy(k => k.Key, System.StringComparer.Ordinal))
        {
            using var ins = _conn.CreateCommand();
            ins.CommandText = "INSERT OR REPLACE INTO yearly (year, kwh, rub) VALUES (?1, ?2, ?3)";
            ins.Parameters.Add(new SqliteParameter("?1", kv.Key));
            ins.Parameters.Add(new SqliteParameter("?2", kv.Value.Kwh));
            ins.Parameters.Add(new SqliteParameter("?3", kv.Value.Rub));
            ins.ExecuteNonQuery();
        }
        tx.Commit();
    }

    /// Компакция: gran=0 → gran=1 (минуты), gran=1 → gran=2 (часы).
    /// Возвращает (число минутных bucket, число часовых bucket).
    public (long Ins, long Ins2) Compact(long nowTs, uint rawRetentionHours)
    {
        long rawCutoff = nowTs - (long)rawRetentionHours * 3600;
        long minuteCutoff = nowTs - 31 * 86400;
        using var tx = _conn.BeginTransaction();

        long ins;
        using (var cmd = _conn.CreateCommand())
        {
            cmd.CommandText =
                "INSERT OR REPLACE INTO samples " +
                "SELECT (ts / 60) * 60, AVG(cpu_w), AVG(gpu_w), AVG(dc_w), AVG(ac_w), " +
                "CASE WHEN SUM(kwh) > 0 THEN SUM(cost_rub) / SUM(kwh) ELSE AVG(tariff) END, " +
                "SUM(cost_rub), SUM(kwh), 1 " +
                "FROM samples WHERE gran = 0 AND ts < ?1 GROUP BY (ts / 60) * 60";
            cmd.Parameters.Add(new SqliteParameter("?1", rawCutoff));
            ins = cmd.ExecuteNonQuery();
        }

        Exec($"DELETE FROM samples WHERE gran = 0 AND ts < {rawCutoff};");

        long ins2;
        using (var cmd = _conn.CreateCommand())
        {
            cmd.CommandText =
                "INSERT OR REPLACE INTO samples " +
                "SELECT (ts / 3600) * 3600, AVG(cpu_w), AVG(gpu_w), AVG(dc_w), AVG(ac_w), " +
                "CASE WHEN SUM(kwh) > 0 THEN SUM(cost_rub) / SUM(kwh) ELSE AVG(tariff) END, " +
                "SUM(cost_rub), SUM(kwh), 2 " +
                "FROM samples WHERE gran = 1 AND ts < ?1 GROUP BY (ts / 3600) * 3600";
            cmd.Parameters.Add(new SqliteParameter("?1", minuteCutoff));
            ins2 = cmd.ExecuteNonQuery();
        }

        Exec($"DELETE FROM samples WHERE gran = 1 AND ts < {minuteCutoff};");
        Exec($"DELETE FROM samples WHERE gran = 0 AND ts < {rawCutoff};");

        tx.Commit();
        return (ins, ins2);
    }

    /// Интервал измерений [from_ts, to_ts] с лимитом строк.
    public List<SampleRow> Series(long fromTs, long toTs, int maxRows)
    {
        using var cmd = _conn.CreateCommand();
        cmd.CommandText =
            "SELECT ts, cpu_w, gpu_w, dc_w, ac_w, tariff, cost_rub, kwh, gran " +
            "FROM samples WHERE ts >= ?1 AND ts <= ?2 ORDER BY ts LIMIT ?3";
        cmd.Parameters.Add(new SqliteParameter("?1", fromTs));
        cmd.Parameters.Add(new SqliteParameter("?2", toTs));
        cmd.Parameters.Add(new SqliteParameter("?3", maxRows));
        var result = new List<SampleRow>();
        using var reader = cmd.ExecuteReader();
        while (reader.Read())
        {
            result.Add(new SampleRow(
                reader.GetInt64(0), reader.GetDouble(1), reader.GetDouble(2),
                reader.GetDouble(3), reader.GetDouble(4), reader.GetDouble(5),
                reader.GetDouble(6), reader.GetDouble(7), reader.GetInt64(8)));
        }
        return result;
    }

    /// Дни из daily (по убыванию, limit).
    public List<(string Key, Totals Totals)> Days(int limit) => PeriodRows("daily", "date", limit);

    /// Месяцы из monthly.
    public List<(string Key, Totals Totals)> Months(int limit) => PeriodRows("monthly", "month", limit);

    /// Годы из yearly.
    public List<(string Key, Totals Totals)> Years(int limit) => PeriodRows("yearly", "year", limit);

    private List<(string, Totals)> PeriodRows(string table, string keyCol, int limit)
    {
        using var cmd = _conn.CreateCommand();
        cmd.CommandText = $"SELECT {keyCol}, kwh, rub FROM {table} ORDER BY {keyCol} DESC LIMIT ?1";
        cmd.Parameters.Add(new SqliteParameter("?1", limit));
        var result = new List<(string, Totals)>();
        using var reader = cmd.ExecuteReader();
        while (reader.Read())
        {
            result.Add((reader.GetString(0), new Totals(reader.GetDouble(1), reader.GetDouble(2))));
        }
        return result;
    }

    /// Записать настройку.
    public void SetSetting(string key, string value)
    {
        using var cmd = _conn.CreateCommand();
        cmd.CommandText = "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)";
        cmd.Parameters.Add(new SqliteParameter("?1", key));
        cmd.Parameters.Add(new SqliteParameter("?2", value));
        cmd.ExecuteNonQuery();
    }

    /// Прочитать настройку (null, если нет).
    public string? GetSetting(string key)
    {
        using var cmd = _conn.CreateCommand();
        cmd.CommandText = "SELECT value FROM settings WHERE key = ?1";
        cmd.Parameters.Add(new SqliteParameter("?1", key));
        var v = cmd.ExecuteScalar();
        if (v is null || v is DBNull) return null;
        return (string)v;
    }

    /// Все настройки по ключам.
    public List<(string Key, string Value)> SettingsAll()
    {
        using var cmd = _conn.CreateCommand();
        cmd.CommandText = "SELECT key, value FROM settings ORDER BY key";
        var result = new List<(string, string)>();
        using var reader = cmd.ExecuteReader();
        while (reader.Read())
        {
            result.Add((reader.GetString(0), reader.GetString(1)));
        }
        return result;
    }

    /// Очистить историю: samples, daily, monthly, yearly, meta.
    public void ClearHistory()
    {
        using var tx = _conn.BeginTransaction();
        Exec("DELETE FROM samples;");
        Exec("DELETE FROM daily;");
        Exec("DELETE FROM monthly;");
        Exec("DELETE FROM yearly;");
        Exec("DELETE FROM meta;");
        tx.Commit();
    }

    /// Начало суток по ключу "YYYY-MM-DD": noon локально; Single→ts, Ambiguous→early,
    /// невалидная дата/None → 0.
    public static long DayStartTsFromKey(string date)
    {
        var parts = date.Split('-');
        if (parts.Length != 3) return 0;
        if (!int.TryParse(parts[0], out int y)) y = 0;
        if (!int.TryParse(parts[1], out int m)) m = 1;
        if (!int.TryParse(parts[2], out int d)) d = 1;
        if (y < 1 || y > 9999 || m < 1 || m > 12 || d < 1 || d > 31) return 0;
        DateTime noon = new DateTime(y, m, d, 12, 0, 0);
        var tz = TimeZoneInfo.Local;
        if (tz.IsInvalidTime(noon)) return 0;
        var offset = tz.GetUtcOffset(noon);
        long ts;
        try
        {
            ts = new DateTimeOffset(noon, offset).ToUnixTimeSeconds();
        }
        catch (ArgumentOutOfRangeException)
        {
            return 0;
        }
        return ts;
    }

    /// Настройки по умолчанию: 13 пар (порядок как в db.rs).
    public static List<(string Key, string Value)> DefaultSettings()
    {
        var t = Tariff.Default();
        var c = Config.Default();
        return new List<(string, string)>
        {
            (SettingsKeys.TariffSingle, RustFormat.DisplayNum(t.SinglePrice)),
            (SettingsKeys.TariffMode, "single"),
            (SettingsKeys.PriceT1, RustFormat.DisplayNum(t.PriceT1)),
            (SettingsKeys.PriceT2, RustFormat.DisplayNum(t.PriceT2)),
            (SettingsKeys.PriceT3, RustFormat.DisplayNum(t.PriceT3)),
            (SettingsKeys.PsuEff, RustFormat.DisplayNum(c.PsuEfficiencyPct)),
            (SettingsKeys.BoardW, RustFormat.DisplayNum(c.BoardVrmFansW)),
            (SettingsKeys.ExtW, RustFormat.DisplayNum(c.MonitorPeripheryW)),
            (SettingsKeys.RamWMode, c.RamWMode),
            (SettingsKeys.RamWManual, RustFormat.DisplayNum(c.RamWManual)),
            (SettingsKeys.PollMs, c.PollIntervalMs.ToString(System.Globalization.CultureInfo.InvariantCulture)),
            (SettingsKeys.WsAddr, c.WsAddress),
            (SettingsKeys.RawRetentionH, c.RawRetentionHours.ToString(System.Globalization.CultureInfo.InvariantCulture)),
        };
    }
}
