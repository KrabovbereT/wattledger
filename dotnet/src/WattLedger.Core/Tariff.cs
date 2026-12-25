namespace WattLedger.Core;

/// <summary>Зона тарифа: T1 — пик, T2 — полупик, T3 — ночь.</summary>
public enum Zone
{
    T1,
    T2,
    T3,
}

/// <summary>Режим тарифа: одноставочный или зональный.</summary>
public enum TariffMode
{
    Single,
    Zones,
}

public static class ZoneExtensions
{
    /// Русская подпись зоны.
    public static string LabelRu(this Zone z) => z switch
    {
        Zone.T1 => "Пик (T1)",
        Zone.T2 => "Полупик (T2)",
        _ => "Ночь (T3)",
    };

    /// Код зоны: "T1"/"T2"/"T3".
    public static string Code(this Zone z) => z switch
    {
        Zone.T1 => "T1",
        Zone.T2 => "T2",
        _ => "T3",
    };

    /// Разбор кода зоны.
    public static Zone FromCode(string code) => code switch
    {
        "T1" => Zone.T1,
        "T2" => Zone.T2,
        "T3" => Zone.T3,
        _ => throw new ArgumentException($"неизвестная зона: {code}"),
    };
}

/// <summary>Интервал зоны [start, end) в часах, end > start.</summary>
public sealed class ZoneSpan
{
    public Zone Zone { get; set; }
    public uint Start { get; set; }
    public uint End { get; set; }

    public ZoneSpan(Zone zone, uint start, uint end)
    {
        Zone = zone;
        Start = start;
        End = end;
    }
}

/// <summary>Тариф: одноставочная цена или зоны с ценами и расписанием.</summary>
public sealed class Tariff
{
    public double SinglePrice { get; set; }
    public TariffMode Mode { get; set; }
    public double PriceT1 { get; set; }
    public double PriceT2 { get; set; }
    public double PriceT3 { get; set; }
    public List<ZoneSpan> Spans { get; set; } = new();

    /// Тариф по умолчанию: single=5.0, mode=Single, t1=7.0, t2=5.6, t3=3.4,
    /// spans: T1[8,11), T1[20,22), T2[11,14), T2[17,20), T3[0,8), T3[14,17), T3[22,24).
    public static Tariff Default() => new Tariff
    {
        SinglePrice = 5.0,
        Mode = TariffMode.Single,
        PriceT1 = 7.0,
        PriceT2 = 5.6,
        PriceT3 = 3.4,
        Spans = new List<ZoneSpan>
        {
            new ZoneSpan(Zone.T1, 8, 11),
            new ZoneSpan(Zone.T1, 20, 22),
            new ZoneSpan(Zone.T2, 11, 14),
            new ZoneSpan(Zone.T2, 17, 20),
            new ZoneSpan(Zone.T3, 0, 8),
            new ZoneSpan(Zone.T3, 14, 17),
            new ZoneSpan(Zone.T3, 22, 24),
        },
    };

    /// Цена для зоны (в одноставочном режиме — single_price).
    public double Price(Zone zone) => Mode == TariffMode.Single
        ? SinglePrice
        : zone switch
        {
            Zone.T1 => PriceT1,
            Zone.T2 => PriceT2,
            _ => PriceT3,
        };

    /// Зона для минуты суток (0..1440): поиск по span-ам, иначе T1.
    public Zone ZoneAtMinute(uint minute)
    {
        foreach (var s in Spans)
        {
            if (minute >= s.Start * 60 && minute < s.End * 60)
            {
                return s.Zone;
            }
        }
        return Zone.T1;
    }

    /// Цена для минуты суток.
    public double PriceAtMinute(uint minute) => Price(ZoneAtMinute(minute));

    /// Доли зон по суммарной длительности span-ов: (t1, t2, t3); total==0 → (1,0,0).
    public (double T1, double T2, double T3) ZoneShare()
    {
        uint t1 = 0, t2 = 0, t3 = 0;
        foreach (var s in Spans)
        {
            uint h = s.End > s.Start ? s.End - s.Start : 0;
            switch (s.Zone)
            {
                case Zone.T1: t1 += h; break;
                case Zone.T2: t2 += h; break;
                case Zone.T3: t3 += h; break;
            }
        }
        uint total = t1 + t2 + t3;
        if (total == 0) return (1.0, 0.0, 0.0);
        return ((double)t1 / total, (double)t2 / total, (double)t3 / total);
    }

    /// Средневзвешенная цена по суточному распределению зон.
    public double WeightedPrice()
    {
        if (Mode == TariffMode.Single) return SinglePrice;
        var (s1, s2, s3) = ZoneShare();
        return s1 * PriceT1 + s2 * PriceT2 + s3 * PriceT3;
    }

    /// Проверка расписания: интервалы не перекрываются и суммарно <= 24 ч.
    /// null — расписание корректно, иначе сообщение об ошибке.
    public string? Validate()
    {
        uint[] cover = new uint[24];
        foreach (var s in Spans)
        {
            if (s.End <= s.Start)
            {
                return $"интервал {s.Zone.Code()} должен быть start < end ({s.Start}..{s.End})";
            }
            if (s.End > 24)
            {
                return $"интервал {s.Zone.Code()} выходит за 24 часа";
            }
            for (uint h = s.Start; h < s.End; h++)
            {
                if (cover[h] != 0)
                {
                    return $"час {h} покрыт дважды ({cover[h]} и 1). Нужно: каждый час ровно одна зона.";
                }
                cover[h] = 1;
            }
        }
        return null;
    }
}
