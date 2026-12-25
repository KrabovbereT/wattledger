//! Интеграционные тесты хранилища WattLedger: schema, агрегаты, закрытие и
//! переключение периодов (день/месяц/год), компакция, история >= 13 месяцев,
//! переживание перезапуска (открытие файла БД заново), настройки.

use std::path::PathBuf;

use chrono::TimeZone;

use wattledger_core::db::*;
use wattledger_core::energy::*;
use wattledger_core::periods::*;
use wattledger_core::settings::*;
use wattledger_core::tariff::*;

fn approx(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// Строка измерений с расчётом кВт·ч и ₽ по тарифу.
fn sample(ts: i64, ac_w: f64, dt_sec: f64, t: &Tariff) -> SampleRow {
    let (kwh, rub) = integrate(ac_w, dt_sec, ts, t);
    SampleRow {
        ts,
        cpu_w: 95.0,
        gpu_w: 128.0,
        dc_w: 266.5,
        ac_w,
        tariff: price_at_ts(t, ts),
        cost_rub: rub,
        kwh,
        gran: 0,
    }
}

/// temp-каталог для тестов БД.
fn temp_db_path(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("wattledger-test-{}", tag));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("wattledger.db");
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(format!("{}-wal", path.to_string_lossy()));
    let _ = std::fs::remove_file(format!("{}-shm", path.to_string_lossy()));
    path
}

/// Полный сутки 1-секундных измерений при 1000 Вт.
fn full_day(start_ts: i64) -> Vec<SampleRow> {
    let t = Tariff::default();
    (0..86_400).map(|i| sample(start_ts + i, 1000.0, 1.0, &t)).collect()
}

#[test]
fn schema_is_created_and_empty() {
    let s = Storage::in_memory().unwrap();
    assert_eq!(s.count_raw().unwrap(), 0);
    assert_eq!(s.first_ts().unwrap(), 0);
    assert_eq!(s.last_ts().unwrap(), 0);
    let d = s.days(10).unwrap();
    assert!(d.is_empty());
}

#[test]
fn one_day_integration_is_24_kwh() {
    let s = Storage::in_memory().unwrap();
    // Локальные сутки: начало сегодняшнего дня.
    let now = chrono::Local::now().timestamp();
    let start = local_day_start(now);
    s.insert_samples(&full_day(start)).unwrap();
    let t = s.close_day(&day_key(now)).unwrap();
    // Физика: 1000 Вт * 24 ч = 24 кВт·ч.
    assert!(approx(t.kwh, 24.0, 1e-6), "kwh = {}", t.kwh);
    // Единый тариф 5 ₽/кВт·ч => 120 ₽.
    assert!(approx(t.rub, 120.0, 1.0), "rub = {}", t.rub);
}

#[test]
fn day_month_year_switch_and_close() {
    let s = Storage::in_memory().unwrap();
    let t = Tariff { single_price: 5.0, ..Tariff::default() };
    // Три дня: 2025-12-30, 2025-12-31, 2026-01-01 (базы — локальная полночь).
    let noon = chrono::Local
        .from_local_datetime(
            &chrono::NaiveDate::from_ymd_opt(2025, 12, 30)
                .unwrap()
                .and_time(chrono::NaiveTime::from_hms_opt(12, 0, 0).unwrap()),
        )
        .single()
        .unwrap()
        .timestamp();
    let d1 = local_day_start(noon);
    let d2 = d1 + 86_400;
    let d3 = d2 + 86_400;
    for (base, watts) in [(d1, 1000.0), (d2, 2000.0), (d3, 1000.0)] {
        let rows: Vec<SampleRow> = (0..86_400).map(|i| sample(base + i, watts, 1.0, &t)).collect();
        s.insert_samples(&rows).unwrap();
    }
    let k1 = s.close_day("2025-12-30").unwrap();
    let k2 = s.close_day("2025-12-31").unwrap();
    let k3 = s.close_day("2026-01-01").unwrap();
    // Физика: 1000 Вт * 24 ч = 24 кВт·ч, 2000 Вт * 24 ч = 48 кВт·ч.
    assert!(approx(k1.kwh, 24.0, 1e-6), "k1 = {}", k1.kwh);
    assert!(approx(k2.kwh, 48.0, 1e-6), "k2 = {}", k2.kwh);
    assert!(approx(k3.kwh, 24.0, 1e-6), "k3 = {}", k3.kwh);

    // Месяцы: декабрь = 72, январь = 24.
    let m12 = s.close_month("2025-12").unwrap();
    let m01 = s.close_month("2026-01").unwrap();
    assert!(approx(m12.kwh, 72.0, 1e-6), "m12 = {}", m12.kwh);
    assert!(approx(m01.kwh, 24.0, 1e-6), "m01 = {}", m01.kwh);

    // Годы: 2025 = 72, 2026 = 24.
    let y25 = s.close_year("2025").unwrap();
    let y26 = s.close_year("2026").unwrap();
    assert!(approx(y25.kwh, 72.0, 1e-6), "y25 = {}", y25.kwh);
    assert!(approx(y26.kwh, 24.0, 1e-6), "y26 = {}", y26.kwh);

    // Проверка списков истории.
    let days = s.days(10).unwrap();
    assert_eq!(days.len(), 3);
    assert_eq!(days[0].0, "2026-01-01"); // DESC
    let months = s.months(10).unwrap();
    assert_eq!(months[0].0, "2026-01");
    let years = s.years(10).unwrap();
    assert_eq!(years[0].0, "2026");

    // Переключение периода по меткам времени.
    assert!(is_new_day(d1, d2));
    assert!(!is_new_day(d1, d1 + 3600));
    assert!(is_new_month(d2, d3));
    assert!(is_new_year(d2, d3));
}

#[test]
fn rebuild_periods_recomputes_from_raw() {
    let s = Storage::in_memory().unwrap();
    let t = Tariff::default();
    let base = local_day_start(
        chrono::Local
            .from_local_datetime(
                &chrono::NaiveDate::from_ymd_opt(2026, 1, 5)
                    .unwrap()
                    .and_time(chrono::NaiveTime::from_hms_opt(12, 0, 0).unwrap()),
            )
            .single()
            .unwrap()
            .timestamp(),
    );
    let rows: Vec<SampleRow> = (0..(10 * 86_400)).map(|i| sample(base + i, 500.0, 1.0, &t)).collect();
    s.insert_samples(&rows).unwrap();
    s.rebuild_periods().unwrap();
    let months = s.months(10).unwrap();
    assert_eq!(months[0].0, "2026-01");
    // Физика: 500 Вт * 24 ч = 12 кВт·ч в сутки, 10 суток = 120 кВт·ч.
    assert!(approx(months[0].1.kwh, 120.0, 1e-3), "kwh = {}", months[0].1.kwh);
    let years = s.years(10).unwrap();
    assert!(approx(years[0].1.kwh, 120.0, 1e-3));
    // 10 закрытых дней.
    assert_eq!(s.days(20).unwrap().len(), 10);
}

#[test]
fn compaction_preserves_energy_and_cost() {
    let s = Storage::in_memory().unwrap();
    let t = Tariff::default();
    // 2 минуты 1-секундных измерений при 300 Вт; база кратна 60, чтобы ровно 2 корзины.
    let base = 1_699_999_980_i64;
    let rows: Vec<SampleRow> = (0..120).map(|i| sample(base + i, 300.0, 1.0, &t)).collect();
    s.insert_samples(&rows).unwrap();
    let before: Vec<SampleRow> = s.series(base, base + 120, 1000).unwrap();
    let kwh_before: f64 = before.iter().map(|r| r.kwh).sum();
    let rub_before: f64 = before.iter().map(|r| r.cost_rub).sum();

    let (mins, hours) = s.compact(base + 120, 0).unwrap();
    assert_eq!(mins, 2, "minutes created = {}", mins);
    assert_eq!(hours, 0);
    assert_eq!(s.count_raw().unwrap(), 0);
    let after: Vec<SampleRow> = s.series(base, base + 120, 1000).unwrap();
    assert_eq!(after.len(), 2);
    let kwh_after: f64 = after.iter().map(|r| r.kwh).sum();
    let rub_after: f64 = after.iter().map(|r| r.cost_rub).sum();
    assert!(approx(kwh_after, kwh_before, 1e-9), "kwh {} vs {}", kwh_after, kwh_before);
    assert!(approx(rub_after, rub_before, 1e-9), "rub {} vs {}", rub_after, rub_before);
    // Усреднённая мощность в сжатой записи сохранена.
    assert!(approx(after[0].ac_w, 300.0, 1e-9), "avg = {}", after[0].ac_w);
    // Ключ минуты кратен 60.
    assert_eq!(after[0].ts % 60, 0);
    assert_eq!(after[0].gran, 1);
}

#[test]
fn history_13_months_survives() {
    let s = Storage::in_memory().unwrap();
    // 13 месяцев часовых агрегатов (по одному часу в сутки, 30 дней в месяце).
    let t = Tariff::default();
    let mut rows = Vec::new();
    let start = chrono::Local.from_local_datetime(&chrono::NaiveDate::from_ymd_opt(2025, 11, 1).unwrap().and_time(chrono::NaiveTime::from_hms_opt(12, 0, 0).unwrap())).single().unwrap().timestamp();
    for m in 0..13 {
        for d in 0..30 {
            let ts = start + (m as i64 * 30 + d as i64) * 86_400;
            let (kwh, rub) = (24.0, 24.0 * t.single_price);
            rows.push(SampleRow { ts, cpu_w: 100.0, gpu_w: 120.0, dc_w: 220.0, ac_w: 240.0, tariff: t.single_price, cost_rub: rub, kwh, gran: 2 });
        }
    }
    s.insert_samples(&rows).unwrap();
    s.rebuild_periods().unwrap();
    let months = s.months(30).unwrap();
    assert!(months.len() >= 13, "months = {}", months.len());
    let years = s.years(10).unwrap();
    assert!(years.len() >= 2, "years = {}", years.len());
    // 13*30 = 390 закрытых дней.
    assert_eq!(s.days(400).unwrap().len(), 390);
}

#[test]
fn history_survives_restart() {
    let path = temp_db_path("restart");
    let t = Tariff::default();
    // Локальная полночь вчерашнего дня — чтобы 1 час измерений целиком в одном дне.
    let base = local_day_start(chrono::Local::now().timestamp() - 86_400);
    {
        let s = Storage::open(&path).unwrap();
        let rows: Vec<SampleRow> = (0..3600).map(|i| sample(base + i, 200.0, 1.0, &t)).collect();
        s.insert_samples(&rows).unwrap();
        s.close_day(&day_key(base)).unwrap();
        s.set_last_ts(base + 3599).unwrap();
        s.set_setting(KEY_TARIFF_SINGLE, "5.7").unwrap();
    }
    // «Перезапуск»: открываем ту же базу заново.
    let s = Storage::open(&path).unwrap();
    let prev = s.close_day(&day_key(base)).unwrap();
    // Физика: 200 Вт * 1 ч = 0.2 кВт·ч.
    assert!(approx(prev.kwh, 0.2, 1e-6), "kwh = {}", prev.kwh);
    assert_eq!(s.last_ts().unwrap(), base + 3599);
    assert_eq!(s.get_setting(KEY_TARIFF_SINGLE).unwrap().unwrap(), "5.7");
    assert_eq!(s.first_ts().unwrap(), base);
}

#[test]
fn settings_round_trip_and_defaults() {
    let s = Storage::in_memory().unwrap();
    for (k, v) in default_settings() {
        s.set_setting(k, &v).unwrap();
    }
    assert_eq!(s.get_setting(KEY_PSU_EFF).unwrap().unwrap(), "90");
    assert_eq!(s.get_setting(KEY_WS_ADDR).unwrap().unwrap(), "127.0.0.1:8765");
    let all = s.settings_all().unwrap();
    assert_eq!(all.len(), default_settings().len());
    // Сброс истории чистит и мету.
    s.set_last_ts(42).unwrap();
    s.clear_history().unwrap();
    assert_eq!(s.last_ts().unwrap(), 0);
    assert_eq!(s.count_raw().unwrap(), 0);
    // Настройки не входят в историю.
    assert_eq!(s.get_setting(KEY_PSU_EFF).unwrap().unwrap(), "90");
}

#[test]
fn config_validation_rejects_remote_websocket() {
    let c = Config::default();
    c.validate().unwrap();
    let bad = Config { ws_address: "192.168.1.10:8765".to_string(), ..Config::default() };
    assert!(bad.validate().is_err());
    let bad2 = Config { psu_efficiency_pct: 120.0, ..Config::default() };
    assert!(bad2.validate().is_err());
}

#[test]
fn series_window_limits_rows() {
    let s = Storage::in_memory().unwrap();
    let t = Tariff::default();
    let base = 1_800_000_000_i64;
    for i in 0..600 {
        s.insert_sample(&sample(base + i, 150.0, 1.0, &t)).unwrap();
    }
    let r = s.series(base, base + 599, 100).unwrap();
    assert_eq!(r.len(), 100);
    assert_eq!(r[0].ts, base);
    assert_eq!(r[99].ts, base + 99);
}

#[test]
fn total_kwh_survives_compact() {
    let s = Storage::in_memory().unwrap();
    let now = chrono::Local::now().timestamp();
    let start = local_day_start(now);
    s.insert_samples(&full_day(start)).unwrap();
    // До компакции: 24 кВт·ч суммой приращений.
    assert!(approx(s.total_kwh().unwrap(), 24.0, 1e-6));
    // Компакция: сырые (raw_retention=0) сворачиваются в минуты,
    // сумма приращений не должна потеряться.
    s.compact(now, 0).unwrap();
    assert!(approx(s.total_kwh().unwrap(), 24.0, 1e-6));
    // Дневные итоги после компакции минут также сохраняют 24 кВт·ч.
    let d = s.day_totals(&day_key(now)).unwrap();
    assert!(approx(d.kwh, 24.0, 1e-6), "day kwh = {}", d.kwh);
}

#[test]
fn history_buckets_aggregate_power_and_energy() {
    let s = Storage::in_memory().unwrap();
    let t = Tariff::default();
    let now: i64 = 1_800_000_000;
    // 24 часа измерений каждые 30 с при 200 Вт AC.
    let mut rows = Vec::new();
    for i in 0..2880 {
        rows.push(sample(now - 24 * 3600 + i * 30, 200.0, 30.0, &t));
    }
    s.insert_samples(&rows).unwrap();
    let b = s.history_buckets(now, 24, 48).unwrap();
    assert!(!b.is_empty() && b.len() <= 48, "buckets = {}", b.len());
    // Бакет 1800 с => средняя мощность ~200 Вт, бакеты внутри окна.
    for x in &b {
        assert!(approx(x.ac_w, 200.0, 1.0), "ac_w = {}", x.ac_w);
        assert!(x.t >= now - 24 * 3600 && x.t < now + 3600, "t = {}", x.t);
    }
    let kwh: f64 = b.iter().map(|x| x.kwh).sum();
    assert!(approx(kwh, 4.8, 0.01), "kwh = {}", kwh);
    // Clamp: hours=3000 -> 168, все строки попадают в окно.
    let b2 = s.history_buckets(now, 3000, 48).unwrap();
    let kwh2: f64 = b2.iter().map(|x| x.kwh).sum();
    assert!(approx(kwh2, 4.8, 0.01), "clamped kwh = {}", kwh2);
    // Окно до данных => пусто.
    let b3 = s.history_buckets(now - 25 * 3600, 1, 6).unwrap();
    assert!(b3.is_empty());
}
