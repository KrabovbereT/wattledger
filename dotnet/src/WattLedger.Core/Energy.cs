namespace WattLedger.Core;

/// <summary>
/// Интегрирование энергии и прогнозы (порт energy.rs).
/// </summary>
public static class Energy
{
    /// Один шаг интегрирования: (прирост кВт·ч, прирост ₽).
    /// Зона берётся по минуте суток в локальном часовом поясе, цена — по тарифу.
    public static (double Kwh, double Rub) Integrate(double acW, double dtSec, long ts, Tariff tariff)
    {
        double kwh = Power.KwhDelta(acW, dtSec);
        double price = PriceAtTs(tariff, ts);
        return (kwh, kwh * price);
    }

    /// Цена (₽/кВт·ч) для метки времени.
    public static double PriceAtTs(Tariff tariff, long ts)
    {
        uint minute = MinuteOfDay(ts);
        return tariff.PriceAtMinute(minute);
    }

    /// Минута суток (0..1440) в локальном часовом поясе.
    public static uint MinuteOfDay(long ts)
    {
        if (TryLocalSingle(ts, out DateTime local))
        {
            return (uint)(local.Hour * 60 + local.Minute);
        }
        return (uint)(RemEuclid(ts, 86_400) / 60);
    }

    /// Час суток (0..23) в локальном часовом поясе.
    public static uint HourOfDay(long ts)
    {
        if (TryLocalSingle(ts, out DateTime local))
        {
            return (uint)local.Hour;
        }
        return (uint)(RemEuclid(ts, 86_400) / 3600);
    }

    /// Годовой прогноз при текущей нагрузке: (кВт·ч за год, ₽ за год).
    public static (double Kwh, double Rub) ForecastYear(double acW, Tariff tariff)
    {
        const double days = 365.0;
        double kwh = acW * 24.0 * days / 1000.0;
        return (kwh, kwh * tariff.WeightedPrice());
    }

    /// Прогноз на остаток года при текущей нагрузке (остаток в сутках).
    public static (double Kwh, double Rub) ForecastRemaining(double acW, Tariff tariff, double daysLeft)
    {
        double kwh = acW * 24.0 * daysLeft / 1000.0;
        return (kwh, kwh * tariff.WeightedPrice());
    }

    /// Стоимость текущей нагрузки в ₽/ч.
    public static double CostPerHour(double acW, Tariff tariff, long ts)
        => acW / 1000.0 * PriceAtTs(tariff, ts);

    /// Полный пересчёт из компонентов: DC -> AC.
    public static (double Dc, double Ac) DcToAc(
        double cpuW, double gpuW, double ramW, double disksW, double nicW, double boardW,
        double psuEff, double extW)
    {
        double dc = Power.DcWatts(cpuW, gpuW, ramW, disksW, nicW, boardW);
        return (dc, Power.AcWatts(dc, psuEff, extW));
    }

    /// Доля компонента в DC (0..1) для таблицы «доля, %».
    public static double Share(double part, double dc)
        => dc <= 0.0 ? 0.0 : part / dc;

    /// Час суток из локального DateTime (для UI и закрытия периодов).
    public static uint HourOfDt(DateTime dt) => (uint)dt.Hour;

    /// rem_euclid как в Rust: всегда неотрицательный остаток.
    internal static long RemEuclid(long x, long m)
    {
        long r = x % m;
        if (r < 0) r += m;
        return r;
    }

    /// Эквивалент chrono Local.timestamp_opt(ts, 0).single(): Some только для однозначного
    /// локального времени (не ambiguous и не invalid).
    internal static bool TryLocalSingle(long ts, out DateTime local)
    {
        local = default;
        DateTimeOffset dto;
        try
        {
            dto = DateTimeOffset.FromUnixTimeSeconds(ts);
        }
        catch (ArgumentOutOfRangeException)
        {
            return false;
        }
        DateTime l = dto.ToLocalTime().DateTime;
        var tz = TimeZoneInfo.Local;
        if (tz.IsAmbiguousTime(l) || tz.IsInvalidTime(l))
        {
            return false;
        }
        local = l;
        return true;
    }
}
