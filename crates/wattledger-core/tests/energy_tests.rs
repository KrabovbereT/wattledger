//! Unit-тесты ядра WattLedger: формулы DC -> AC, кВт·ч, тарифы и дневные зоны.

use chrono::TimeZone;
use wattledger_core::energy::*;
use wattledger_core::power::*;
use wattledger_core::tariff::*;

/// эталонные компоненты машины (Ryzen 7 5800X + RX 7800 XT).
const CPU_W: f64 = 95.0;
const GPU_W: f64 = 128.0;
const RAM_W: f64 = 3.0;
const DISK_W: f64 = 4.0;
const NIC_W: f64 = 1.5;
const BOARD_W: f64 = 35.0;

fn approx(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn dc_sum_is_component_sum() {
    let dc = dc_watts(CPU_W, GPU_W, RAM_W, DISK_W, NIC_W, BOARD_W);
    assert!(approx(dc, 266.5, 1e-9), "dc = {}", dc);
}

#[test]
fn ac_at_default_90_percent_with_monitor() {
    let dc = dc_watts(CPU_W, GPU_W, RAM_W, DISK_W, NIC_W, BOARD_W);
    let ac = ac_watts(dc, DEFAULT_PSU_EFFICIENCY, 45.0);
    // 266.5 / 0.9 + 45 (монитор) = 341.1111...
    assert!(approx(ac, 341.1111, 1e-3), "ac = {}", ac);
}

#[test]
fn ac_with_gold_89_percent() {
    let dc = 200.0;
    let ac = ac_watts(dc, 89.0, 0.0);
    assert!(approx(ac, 224.7191, 1e-3), "ac = {}", ac);
}

#[test]
fn ac_zero_load() {
    assert_eq!(ac_watts(0.0, 90.0, 0.0), 0.0);
    assert_eq!(ac_watts(0.0, 90.0, 45.0), 45.0);
}

#[test]
fn invalid_psu_efficiency_is_ignored() {
    // КПД < 1% трактуем как 100% (защита от деления на ноль).
    assert!(approx(ac_watts(100.0, 0.0, 0.0), 100.0, 1e-9));
}

#[test]
fn kwh_formula_is_ac_times_dt_over_3_600_000() {
    // 1000 Вт, 3600 с => ровно 1.0 кВт·ч.
    let k = kwh_delta(1000.0, 3600.0);
    assert!(approx(k, 1.0, 1e-12), "kwh = {}", k);
    // 1 секунда при 296.0556 Вт.
    let k1 = kwh_delta(296.0556, 1.0);
    assert!(approx(k1, 296.0556 / 3_600_000.0, 1e-12));
}

#[test]
fn integrate_one_hour_at_single_tariff() {
    let t = Tariff { single_price: 5.0, ..Tariff::default() };
    let ts = 1_700_000_000_i64;
    let (kwh, rub) = integrate(1000.0, 3600.0, ts, &t);
    assert!(approx(kwh, 1.0, 1e-12));
    assert!(approx(rub, 5.0, 1e-12));
}

#[test]
fn day_zone_prices_at_key_minutes() {
    let mut t = Tariff::default();
    t.mode = TariffMode::Zones;
    assert_eq!(t.zone_at_minute(300), Zone::T3); // 05:00 — ночь
    assert_eq!(t.zone_at_minute(600), Zone::T1); // 10:00 — пик
    assert_eq!(t.zone_at_minute(660), Zone::T2); // 11:00 — полупик
    assert_eq!(t.zone_at_minute(1170), Zone::T2); // 19:30 — полупик
    assert_eq!(t.zone_at_minute(1260), Zone::T1); // 21:00 — пик
    assert_eq!(t.zone_at_minute(1439), Zone::T3); // 23:59 — ночь
    assert!(approx(t.price_at_minute(300), 3.4, 1e-12));
    assert!(approx(t.price_at_minute(600), 7.0, 1e-12));
    assert!(approx(t.price_at_minute(660), 5.6, 1e-12));
}

#[test]
fn zone_cost_hour_matches_zone_price() {
    let mut t = Tariff::default();
    t.mode = TariffMode::Zones;
    // 05:00 — ночная зона 3.4 ₽/кВт·ч.
    // 05:00 по локальному времени UTC+7 (Новосибирск) = ts 1700000000 + ...
    let ts_local_5 = local_ts_at_hour(5);
    let (kwh, rub) = integrate(1000.0, 3600.0, ts_local_5, &t);
    let price = price_at_ts(&t, ts_local_5);
    assert!(approx(kwh, 1.0, 1e-12));
    assert!(approx(rub, price, 1e-9), "rub={} price={}", rub, price);
    assert!(hour_of_day(ts_local_5) == 5, "hour={}", hour_of_day(ts_local_5));
    assert!(minute_of_day(ts_local_5) == 300);
}

fn local_ts_at_hour(h: u32) -> i64 {
    // Сегодня в HH:00 локального времени.
    let now = chrono::Local::now();
    let today = now.date_naive();
    let ndt = today.and_time(chrono::NaiveTime::from_hms_opt(h, 0, 0).unwrap());
    chrono::Local.from_local_datetime(&ndt).single().unwrap().timestamp()
}

#[test]
fn weighted_price_of_default_zones() {
    let mut t = Tariff::default();
    t.mode = TariffMode::Zones;
    let (s1, s2, s3) = t.zone_share();
    // T1: 8..11 и 20..22 = 5 ч, T2: 11..14 и 17..20 = 6 ч, T3: 0..8, 14..17, 22..24 = 13 ч.
    assert!(approx(s1, 5.0 / 24.0, 1e-12), "s1 = {}", s1);
    assert!(approx(s2, 6.0 / 24.0, 1e-12), "s2 = {}", s2);
    assert!(approx(s3, 13.0 / 24.0, 1e-12), "s3 = {}", s3);
    let w = t.weighted_price();
    let expect = (5.0 * 7.0 + 6.0 * 5.6 + 13.0 * 3.4) / 24.0;
    assert!(approx(w, expect, 1e-12), "w = {}", w);
}

#[test]
fn tariff_validation_rejects_overlap() {
    let t = Tariff {
        spans: vec![
            ZoneSpan { zone: Zone::T1, start: 8, end: 12 },
            ZoneSpan { zone: Zone::T2, start: 11, end: 14 },
        ],
        ..Tariff::default()
    };
    let err = t.validate().unwrap_err();
    assert!(err.contains("дважды"), "err = {}", err);
}

#[test]
fn tariff_validation_rejects_bad_interval() {
    let t = Tariff {
        spans: vec![ZoneSpan { zone: Zone::T1, start: 12, end: 8 }],
        ..Tariff::default()
    };
    assert!(t.validate().is_err());
    let t2 = Tariff {
        spans: vec![ZoneSpan { zone: Zone::T1, start: 20, end: 25 }],
        ..Tariff::default()
    };
    assert!(t2.validate().is_err());
    // Корректное расписание проходит.
    Tariff::default().validate().unwrap();
}

#[test]
fn price_per_hour_w_and_cost_per_hour() {
    let t = Tariff::default();
    assert!(approx(price_per_hour_w(1000.0, t.single_price), 5.0, 1e-12));
    assert!(approx(cost_per_hour(1000.0, &t, 1_700_000_000), 5.0, 1e-12));
}

#[test]
fn forecast_year_at_300_w() {
    let t = Tariff::default();
    let (kwh, rub) = forecast_year(300.0, &t);
    assert!(approx(kwh, 300.0 * 24.0 * 365.0 / 1000.0, 1e-9), "kwh = {}", kwh);
    assert!(approx(rub, kwh * t.single_price, 1e-9));
}

#[test]
fn share_of_component_in_dc() {
    let dc = dc_watts(CPU_W, GPU_W, RAM_W, DISK_W, NIC_W, BOARD_W);
    assert!(approx(share(CPU_W, dc), 95.0 / 266.5, 1e-12));
    assert_eq!(share(10.0, 0.0), 0.0);
}

#[test]
fn dc_to_ac_full_path() {
    let (dc, ac) = dc_to_ac(CPU_W, GPU_W, RAM_W, DISK_W, NIC_W, BOARD_W, DEFAULT_PSU_EFFICIENCY, 45.0);
    assert!(approx(dc, 266.5, 1e-9));
    // AC = DC / 0.9 + 45 (внешние устройства) = 341.1111...
    assert!(approx(ac, 341.1111, 1e-3), "ac = {}", ac);
}
