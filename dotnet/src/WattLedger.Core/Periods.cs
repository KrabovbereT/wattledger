namespace WattLedger.Core;

/// <summary>
/// Ключи периодов и границы суток в локальном часовом поясе (порт periods.rs).
/// </summary>
public static class Periods
{
    /// Ключ дня "YYYY-MM-DD" (локальный).
    public static string DayKey(long ts)
    {
        DateTime local = LocalFromTs(ts);
        return local.ToString("yyyy-MM-dd", System.Globalization.CultureInfo.InvariantCulture);
    }

    /// Ключ месяца "YYYY-MM" (локальный).
    public static string MonthKey(long ts)
    {
        DateTime local = LocalFromTs(ts);
        return local.ToString("yyyy-MM", System.Globalization.CultureInfo.InvariantCulture);
    }

    /// Ключ года "YYYY" (локальный).
    public static string YearKey(long ts)
    {
        DateTime local = LocalFromTs(ts);
        return local.Year.ToString(System.Globalization.CultureInfo.InvariantCulture);
    }

    /// 1970-01-01 + ts.max(0) дней.
    public static DateTime NaiveFromUtc(long ts)
        => new DateTime(1970, 1, 1).AddDays(Math.Max(ts, 0));

    /// Начало локальных суток для метки ts.
    /// Single → timestamp; Ambiguous → early; None (invalid/gap) → ts.
    public static long LocalDayStart(long ts)
    {
        DateTime local;
        try
        {
            local = DateTimeOffset.FromUnixTimeSeconds(ts).ToLocalTime().DateTime;
        }
        catch (ArgumentOutOfRangeException)
        {
            return ts;
        }
        DateTime dayStart = local.Date;
        var tz = TimeZoneInfo.Local;
        if (tz.IsInvalidTime(dayStart)) return ts;
        var offset = tz.GetUtcOffset(dayStart);
        return new DateTimeOffset(dayStart, offset).ToUnixTimeSeconds();
    }

    /// Смена дня: ключ дня ts не совпадает с prevKey.
    public static bool IsNewDay(string prevKey, long ts) => DayKey(ts) != prevKey;

    /// Смена месяца.
    public static bool IsNewMonth(string prevKey, long ts) => MonthKey(ts) != prevKey;

    /// Смена года.
    public static bool IsNewYear(string prevKey, long ts) => YearKey(ts) != prevKey;

    /// Остаток суток до 31.12 23:59:59 локально.
    public static double DaysLeftInYear(long ts)
    {
        DateTime local;
        try
        {
            local = DateTimeOffset.FromUnixTimeSeconds(ts).ToLocalTime().DateTime;
        }
        catch (ArgumentOutOfRangeException)
        {
            return 0.0;
        }
        int year = local.Year;
        DateTime endNaive = new DateTime(year, 12, 31, 23, 59, 59);
        var tz = TimeZoneInfo.Local;
        if (tz.IsInvalidTime(endNaive)) return 0.0;
        var offset = tz.GetUtcOffset(endNaive);
        long endTs = new DateTimeOffset(endNaive, offset).ToUnixTimeSeconds();
        double secs = endTs - ts;
        return Math.Max(secs / 86400.0, 0.0);
    }

    /// Ключ сегодняшнего дня "%Y-%m-%d".
    public static string TodayKey() => DayKey(NowTs());

    /// Ключ вчерашнего дня (сегодня − 1 день).
    public static string YesterdayKey()
    {
        DateTime today = LocalFromTs(NowTs());
        return today.AddDays(-1).ToString("yyyy-MM-dd", System.Globalization.CultureInfo.InvariantCulture);
    }

    /// Ключ текущего месяца "%Y-%m".
    public static string CurrentMonthKey() => MonthKey(NowTs());

    /// Ключ предыдущего месяца: м==1 → "{y-1}-12", иначе "{y}-{m-1:02}".
    public static string PrevMonthKey()
    {
        DateTime today = LocalFromTs(NowTs());
        int y = today.Year;
        int m = today.Month;
        if (m == 1)
        {
            return $"{y - 1}-12";
        }
        return $"{y}-{m - 1:00}";
    }

    /// Ключ текущего года.
    public static string CurrentYearKey() => YearKey(NowTs());

    /// Ключ предыдущего года (year − 1).
    public static string PrevYearKey()
    {
        DateTime today = LocalFromTs(NowTs());
        return (today.Year - 1).ToString(System.Globalization.CultureInfo.InvariantCulture);
    }

    private static long NowTs() => DateTimeOffset.UtcNow.ToUnixTimeSeconds();

    /// Локальный DateTime из unix-метки; вне диапазона — naive_from_utc.
    private static DateTime LocalFromTs(long ts)
    {
        try
        {
            return DateTimeOffset.FromUnixTimeSeconds(ts).ToLocalTime().DateTime;
        }
        catch (ArgumentOutOfRangeException)
        {
            return NaiveFromUtc(ts);
        }
    }
}
