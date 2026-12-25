use crate::power::{ac_watts, dc_watts, kwh_delta};
use crate::tariff::Tariff;
use chrono::{DateTime, Local, TimeZone, Timelike};

/// Один шаг интегрирования: возвращает (прирост кВт·ч, прирост ₽).
///
/// `ts` — метка времени снятия измерения; зона берётся по минуте суток
/// в локальном часовом поясе, цена — по тарифу.
pub fn integrate(ac_w: f64, dt_sec: f64, ts: i64, tariff: &Tariff) -> (f64, f64) {
    let kwh = kwh_delta(ac_w, dt_sec);
    let price = price_at_ts(tariff, ts);
    (kwh, kwh * price)
}

/// Цена (₽/кВт·ч) для метки времени.
pub fn price_at_ts(tariff: &Tariff, ts: i64) -> f64 {
    let minute = minute_of_day(ts);
    tariff.price_at_minute(minute)
}

/// Минута суток (0..1440) в локальном часовом поясе.
pub fn minute_of_day(ts: i64) -> u32 {
    match Local.timestamp_opt(ts, 0).single() {
        Some(dt) => dt.hour() * 60 + dt.minute(),
        None => (ts.rem_euclid(86_400) / 60) as u32,
    }
}

/// Час суток (0..23) в локальном часовом поясе.
pub fn hour_of_day(ts: i64) -> u32 {
    match Local.timestamp_opt(ts, 0).single() {
        Some(dt) => dt.hour(),
        None => (ts.rem_euclid(86_400) / 3600) as u32,
    }
}

/// Годовой прогноз при текущей нагрузке.
///
/// Возвращает (кВт·ч за год, ₽ за год). Учитывает суточное распределение зон
/// через средневзвешенную цену.
pub fn forecast_year(ac_w: f64, tariff: &Tariff) -> (f64, f64) {
    let days = 365.0;
    let kwh = ac_w * 24.0 * days / 1000.0;
    (kwh, kwh * tariff.weighted_price())
}

/// Прогноз на остаток года при текущей нагрузке (остаток в сутках).
pub fn forecast_remaining(ac_w: f64, tariff: &Tariff, days_left: f64) -> (f64, f64) {
    let kwh = ac_w * 24.0 * days_left / 1000.0;
    (kwh, kwh * tariff.weighted_price())
}

/// Стоимость текущей нагрузки в ₽/ч.
pub fn cost_per_hour(ac_w: f64, tariff: &Tariff, ts: i64) -> f64 {
    ac_w / 1000.0 * price_at_ts(tariff, ts)
}

/// Полный пересчёт из компонентов: DC -> AC.
pub fn dc_to_ac(cpu_w: f64, gpu_w: f64, ram_w: f64, disks_w: f64, nic_w: f64, board_w: f64, psu_eff: f64, ext_w: f64) -> (f64, f64) {
    let dc = dc_watts(cpu_w, gpu_w, ram_w, disks_w, nic_w, board_w);
    (dc, ac_watts(dc, psu_eff, ext_w))
}

/// Доля компонента в DC (0..1) для таблицы «доля, %».
pub fn share(part: f64, dc: f64) -> f64 {
    if dc <= 0.0 {
        0.0
    } else {
        part / dc
    }
}

/// Час суток из DateTime (для UI и закрытия периодов).
pub fn hour_of_dt(dt: &DateTime<Local>) -> u32 {
    dt.hour()
}
