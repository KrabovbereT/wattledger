use serde::{Deserialize, Serialize};

/// Зона суток: Т1 — пик, Т2 — полупик, Т3 — ночь.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Zone {
    T1,
    T2,
    T3,
}

impl Zone {
    pub fn label_ru(&self) -> &'static str {
        match self {
            Zone::T1 => "Пик (T1)",
            Zone::T2 => "Полупик (T2)",
            Zone::T3 => "Ночь (T3)",
        }
    }
    pub fn code(&self) -> &'static str {
        match self {
            Zone::T1 => "T1",
            Zone::T2 => "T2",
            Zone::T3 => "T3",
        }
    }
    pub fn from_code(code: &str) -> Option<Zone> {
        match code.trim().to_ascii_uppercase().as_str() {
            "T1" => Some(Zone::T1),
            "T2" => Some(Zone::T2),
            "T3" => Some(Zone::T3),
            _ => None,
        }
    }
}

/// Режим тарификации: единый тариф или дневные зоны.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TariffMode {
    Single,
    Zones,
}

/// Один интервал зоны: часы [start, end) суточного времени, end всегда > start.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZoneSpan {
    pub zone: Zone,
    pub start: u32,
    pub end: u32,
}

/// Тарифный план.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tariff {
    /// Единый тариф, ₽/кВт·ч.
    pub single_price: f64,
    /// Режим.
    pub mode: TariffMode,
    /// Цены по зонам (₽/кВт·ч), используется при TariffMode::Zones.
    pub price_t1: f64,
    pub price_t2: f64,
    pub price_t3: f64,
    /// Расписание зон (интервалы часов). Интервалы не должны перекрываться.
    pub spans: Vec<ZoneSpan>,
}

impl Default for Tariff {
    fn default() -> Self {
        // Типовой российский суточный рисунок: пик, полупик, ночь.
        Self {
            single_price: 5.0,
            mode: TariffMode::Single,
            price_t1: 7.0,
            price_t2: 5.6,
            price_t3: 3.4,
            spans: vec![
                ZoneSpan { zone: Zone::T1, start: 8, end: 11 },
                ZoneSpan { zone: Zone::T1, start: 20, end: 22 },
                ZoneSpan { zone: Zone::T2, start: 11, end: 14 },
                ZoneSpan { zone: Zone::T2, start: 17, end: 20 },
                ZoneSpan { zone: Zone::T3, start: 0, end: 8 },
                ZoneSpan { zone: Zone::T3, start: 14, end: 17 },
                ZoneSpan { zone: Zone::T3, start: 22, end: 24 },
            ],
        }
    }
}

impl Tariff {
    /// Цена для указанной зоны.
    pub fn price(&self, zone: Zone) -> f64 {
        match self.mode {
            TariffMode::Single => self.single_price,
            TariffMode::Zones => match zone {
                Zone::T1 => self.price_t1,
                Zone::T2 => self.price_t2,
                Zone::T3 => self.price_t3,
            },
        }
    }

    /// Зона для минуты суток [0..1440). Если интервалы не покрывают минуту —
    /// используется единый тариф (T1 как условная зона).
    pub fn zone_at_minute(&self, minute_of_day: u32) -> Zone {
        for s in &self.spans {
            if minute_of_day >= s.start * 60 && minute_of_day < s.end * 60 {
                return s.zone;
            }
        }
        Zone::T1
    }

    /// Цена для минуты суток.
    pub fn price_at_minute(&self, minute_of_day: u32) -> f64 {
        self.price(self.zone_at_minute(minute_of_day))
    }

    /// Доля суток (0..1) каждой зоны — нужно для годового прогноза.
    pub fn zone_share(&self) -> (f64, f64, f64) {
        let mut t1 = 0u32;
        let mut t2 = 0u32;
        let mut t3 = 0u32;
        for s in &self.spans {
            let h = s.end.saturating_sub(s.start);
            match s.zone {
                Zone::T1 => t1 += h,
                Zone::T2 => t2 += h,
                Zone::T3 => t3 += h,
            }
        }
        let total = t1 + t2 + t3;
        if total == 0 {
            return (1.0, 0.0, 0.0);
        }
        (
            t1 as f64 / total as f64,
            t2 as f64 / total as f64,
            t3 as f64 / total as f64,
        )
    }

    /// Средневзвешенная цена по суточному распределению зон.
    pub fn weighted_price(&self) -> f64 {
        if self.mode == TariffMode::Single {
            return self.single_price;
        }
        let (s1, s2, s3) = self.zone_share();
        s1 * self.price_t1 + s2 * self.price_t2 + s3 * self.price_t3
    }

    /// Проверка расписания: интервалы не перекрываются и суммарно <= 24 ч.
    pub fn validate(&self) -> Result<(), String> {
        let mut cover: [Option<&'static str>; 24] = [None; 24];
        for s in &self.spans {
            if s.end <= s.start {
                return Err(format!("интервал {} должен быть start < end ({}..{})", s.zone.code(), s.start, s.end));
            }
            if s.end > 24 {
                return Err(format!("интервал {} выходит за 24 часа", s.zone.code()));
            }
            for h in s.start..s.end {
                if let Some(prev) = cover[h as usize] {
                    return Err(format!("час {} покрыт дважды ({} и {}). Нужно: каждый час ровно одна зона.", h, prev, s.zone.code()));
                }
                cover[h as usize] = Some(s.zone.code());
            }
        }
        Ok(())
    }
}
