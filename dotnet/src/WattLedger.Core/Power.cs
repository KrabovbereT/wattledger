namespace WattLedger.Core;

/// <summary>
/// Расчёт мощности и энергии (порт power.rs).
/// </summary>
public static class Power
{
    /// КПД блока питания в процентах, по умолчанию 90%.
    public const double DefaultPsuEfficiency = 90.0;

    /// DC = CPU Package + GPU Board + RAM + Disks + NIC + Board/VRM/Fans.
    public static double DcWatts(double cpuW, double gpuW, double ramW, double disksW, double nicW, double boardW)
        => Model.DcParts(cpuW, gpuW, ramW, disksW, nicW, boardW);

    /// Нормализация КПД: принимаем и проценты (90 → 0.90), и доли (0.90).
    /// Вне разумного диапазона 50..99% — безопасное значение 0.90.
    public static double NormEff(double e)
    {
        double v = e > 1.0 ? e / 100.0 : e;
        return (v > 0.5 && v <= 0.99) ? v : 0.90;
    }

    /// AC = DC / PSU_Efficiency + External_Monitor_Peripherals.
    public static double AcWatts(double dcW, double psuEff, double extW)
        => dcW / NormEff(psuEff) + extW;

    /// kWh += AC_W * dt_sec / 3_600_000.
    public static double KwhDelta(double acW, double dtSec)
        => acW * dtSec / 3_600_000.0;

    /// Стоимость: cost = kWh * tariff_rub_per_kwh.
    public static double CostRub(double kwh, double tariffRubPerKwh)
        => kwh * tariffRubPerKwh;

    /// Стоимость текущей нагрузки в ₽/ч: (AC_W / 1000) * тариф.
    public static double PricePerHourW(double acW, double tariffRubPerKwh)
        => acW / 1000.0 * tariffRubPerKwh;

    /// Округление до digits знаков после запятой для отображения.
    public static double Round(double v, int digits)
    {
        double m = Math.Pow(10.0, digits);
        return Math.Round(v * m, MidpointRounding.AwayFromZero) / m;
    }
}
