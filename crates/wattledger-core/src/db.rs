use chrono::TimeZone;
use rusqlite::{params, Connection, Row};
use serde::Serialize;
use std::path::Path;
use std::sync::Mutex;

use crate::periods::{day_key, local_day_start};
use crate::settings::*;

/// Строка измерений (обязательные колонки по спецификации:
/// samples(ts, cpu_w, gpu_w, dc_w, ac_w, tariff, cost_rub)).
///
/// Дополнительные колонки `kwh` и `gran` — документированное расширение
/// (накопленные кВт·ч и гранулярность записи), они не меняют обязательную схему.
#[derive(Debug, Clone)]
pub struct SampleRow {
    pub ts: i64,
    pub cpu_w: f64,
    pub gpu_w: f64,
    pub dc_w: f64,
    pub ac_w: f64,
    pub tariff: f64,
    pub cost_rub: f64,
    pub kwh: f64,
    pub gran: i64,
}

impl SampleRow {
    /// Строка из строки БД.
    pub fn from_row(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            ts: row.get(0)?,
            cpu_w: row.get(1)?,
            gpu_w: row.get(2)?,
            dc_w: row.get(3)?,
            ac_w: row.get(4)?,
            tariff: row.get(5)?,
            cost_rub: row.get(6)?,
            kwh: row.get(7)?,
            gran: row.get(8)?,
        })
    }
}

/// Итоги периода: кВт·ч и ₽.
#[derive(Debug, Clone, Copy, Default)]
pub struct Totals {
    pub kwh: f64,
    pub rub: f64,
}

/// Бакет истории для графика: старт бакета (unix), средняя AC-мощность,
/// суммарные кВт·ч внутри бакета.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct HistoryBucket {
    pub t: i64,
    pub ac_w: f64,
    pub kwh: f64,
}

/// Хранилище WattLedger (SQLite, WAL).
pub struct Storage {
    conn: Mutex<Connection>,
}

impl Storage {
    /// Открыть (создать при необходимости) базу и инициализировать схему.
    pub fn open(path: &Path) -> rusqlite::Result<Storage> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let conn = Connection::open(path)?;
        let storage = Storage { conn: Mutex::new(conn) };
        storage.init_schema()?;
        Ok(storage)
    }

    /// Открыть базу по умолчанию (`%ProgramData%\WattLedger\wattledger.db`).
    pub fn open_default() -> rusqlite::Result<Storage> {
        Storage::open(&crate::paths::db_path())
    }

    /// В памяти, для тестов.
    pub fn in_memory() -> rusqlite::Result<Storage> {
        let conn = Connection::open_in_memory()?;
        let storage = Storage { conn: Mutex::new(conn) };
        storage.init_schema()?;
        Ok(storage)
    }

    pub fn init_schema(&self) -> rusqlite::Result<()> {
        let c = self.conn.lock().unwrap();
        c.pragma_update(None, "journal_mode", "WAL")?;
        c.pragma_update(None, "synchronous", "NORMAL")?;
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS samples(
                ts INTEGER NOT NULL,
                cpu_w REAL NOT NULL,
                gpu_w REAL NOT NULL,
                dc_w REAL NOT NULL,
                ac_w REAL NOT NULL,
                tariff REAL NOT NULL,
                cost_rub REAL NOT NULL,
                kwh REAL NOT NULL DEFAULT 0,
                gran INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (ts, gran));
             CREATE INDEX IF NOT EXISTS idx_samples_ts ON samples(ts);

             CREATE TABLE IF NOT EXISTS daily(
                date TEXT PRIMARY KEY,
                kwh REAL NOT NULL,
                rub REAL NOT NULL);
             CREATE TABLE IF NOT EXISTS monthly(
                month TEXT PRIMARY KEY,
                kwh REAL NOT NULL,
                rub REAL NOT NULL);
             CREATE TABLE IF NOT EXISTS yearly(
                year TEXT PRIMARY KEY,
                kwh REAL NOT NULL,
                rub REAL NOT NULL);

             CREATE TABLE IF NOT EXISTS settings(
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL);

             CREATE TABLE IF NOT EXISTS meta(
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL);

             CREATE TABLE IF NOT EXISTS machine(
                id TEXT PRIMARY KEY,
                first_seen_ts INTEGER NOT NULL,
                last_seen_ts INTEGER NOT NULL);

             CREATE TABLE IF NOT EXISTS hardware_profile(
                machine_id TEXT PRIMARY KEY,
                scanned_ts INTEGER NOT NULL,
                profile_json TEXT NOT NULL);",
        )?;
        Ok(())
    }

    /// Вставить измерение.
    pub fn insert_sample(&self, s: &SampleRow) -> rusqlite::Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT OR REPLACE INTO samples(ts, cpu_w, gpu_w, dc_w, ac_w, tariff, cost_rub, kwh, gran)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![s.ts, s.cpu_w, s.gpu_w, s.dc_w, s.ac_w, s.tariff, s.cost_rub, s.kwh, s.gran],
        )?;
        Ok(())
    }

    pub fn insert_samples(&self, rows: &[SampleRow]) -> rusqlite::Result<()> {
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        for s in rows {
            tx.execute(
                "INSERT OR REPLACE INTO samples(ts, cpu_w, gpu_w, dc_w, ac_w, tariff, cost_rub, kwh, gran)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![s.ts, s.cpu_w, s.gpu_w, s.dc_w, s.ac_w, s.tariff, s.cost_rub, s.kwh, s.gran],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn last_ts(&self) -> rusqlite::Result<i64> {
        let c = self.conn.lock().unwrap();
        let v: Option<i64> = c
            .query_row(
                "SELECT CAST(value AS INTEGER) FROM meta WHERE key='last_sample_ts'",
                [],
                |r| r.get(0),
            )
            .ok();
        Ok(v.unwrap_or(0))
    }

    pub fn set_last_ts(&self, ts: i64) -> rusqlite::Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT OR REPLACE INTO meta(key, value) VALUES ('last_sample_ts', ?1)",
            params![ts.to_string()],
        )?;
        Ok(())
    }

    /// Первая метка в истории (для проверки «история переживает перезапуск»).
    pub fn first_ts(&self) -> rusqlite::Result<i64> {
        let c = self.conn.lock().unwrap();
        let v: Option<i64> = c.query_row("SELECT MIN(ts) FROM samples", [], |r| r.get(0))?;
        Ok(v.unwrap_or(0))
    }

    pub fn count_raw(&self) -> rusqlite::Result<i64> {
        let c = self.conn.lock().unwrap();
        let v: i64 = c.query_row("SELECT COUNT(*) FROM samples WHERE gran=0", [], |r| r.get(0))?;
        Ok(v)
    }

    /// Сумма всех приращений кВт·ч (колонка kwh хранит приращение за интервал;
    /// компакция суммирует группы, итог сохраняется).
    pub fn total_kwh(&self) -> rusqlite::Result<f64> {
        let c = self.conn.lock().unwrap();
        let v: f64 = c.query_row("SELECT COALESCE(SUM(kwh),0) FROM samples", [], |r| r.get(0))?;
        Ok(v)
    }

    /// История для графика: бакеты за последние `hours` часов, ~`buckets` шт.
    /// Каждый бакет: старт `t`, средняя AC-мощность, суммарные кВт·ч.
    /// Берутся все строки (сырые gran=0 и агрегаты после компакции), чтобы
    /// график покрывал период дольше сырого хранения.
    pub fn history_buckets(
        &self,
        now_ts: i64,
        hours: i64,
        buckets: i64,
    ) -> rusqlite::Result<Vec<HistoryBucket>> {
        let hours = hours.clamp(1, 168);
        let buckets = buckets.clamp(6, 96);
        let t0 = now_ts - hours * 3600;
        // Размер бакета в секундах (целочисленное деление в SQLite).
        let bs = (hours * 3600 / buckets).max(60);
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT ((ts - ?1) / ?2) * ?2 + ?1 AS b, AVG(ac_w), SUM(kwh)
             FROM samples WHERE ts >= ?1 AND ts < ?3
             GROUP BY b ORDER BY b",
        )?;
        let rows = stmt.query_map(params![t0, bs, now_ts + bs], |r| {
            Ok(HistoryBucket {
                t: r.get(0)?,
                ac_w: r.get(1)?,
                kwh: r.get(2)?,
            })
        })?;
        rows.collect()
    }

    /// Итоги за день: сумма из samples (day = локальные сутки).
    pub fn day_totals(&self, date: &str) -> rusqlite::Result<Totals> {
        // Границы локального дня по ключу даты.
        let ts = day_start_ts_from_key(date);
        let start = local_day_start(ts);
        let end = start + 86_400;
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT COALESCE(SUM(kwh),0), COALESCE(SUM(cost_rub),0)
             FROM samples WHERE ts >= ?1 AND ts < ?2",
        )?;
        let (kwh, rub) = stmt.query_row(params![start, end], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(Totals { kwh, rub })
    }

    /// Итоги за месяц: сумма по daily.
    pub fn month_totals(&self, month: &str) -> rusqlite::Result<Totals> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT COALESCE(SUM(kwh),0), COALESCE(SUM(rub),0) FROM daily WHERE date LIKE ?1",
        )?;
        let (kwh, rub) = stmt.query_row(params![format!("{}%", month)], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(Totals { kwh, rub })
    }

    /// Итоги за год: сумма по daily.
    pub fn year_totals(&self, year: &str) -> rusqlite::Result<Totals> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT COALESCE(SUM(kwh),0), COALESCE(SUM(rub),0) FROM daily WHERE date LIKE ?1",
        )?;
        let (kwh, rub) = stmt.query_row(params![format!("{}%", year)], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(Totals { kwh, rub })
    }

    /// Закрыть день: посчитать из samples и записать в daily.
    pub fn close_day(&self, date: &str) -> rusqlite::Result<Totals> {
        let t = self.day_totals(date)?;
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT OR REPLACE INTO daily(date, kwh, rub) VALUES (?1, ?2, ?3)",
            params![date, t.kwh, t.rub],
        )?;
        Ok(t)
    }

    /// Закрыть месяц: посчитать из daily и записать в monthly.
    pub fn close_month(&self, month: &str) -> rusqlite::Result<Totals> {
        let t = self.month_totals(month)?;
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT OR REPLACE INTO monthly(month, kwh, rub) VALUES (?1, ?2, ?3)",
            params![month, t.kwh, t.rub],
        )?;
        Ok(t)
    }

    /// Закрыть год: посчитать из daily и записать в yearly.
    pub fn close_year(&self, year: &str) -> rusqlite::Result<Totals> {
        let t = self.year_totals(year)?;
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT OR REPLACE INTO yearly(year, kwh, rub) VALUES (?1, ?2, ?3)",
            params![year, t.kwh, t.rub],
        )?;
        Ok(t)
    }

    /// Полная пересчёт истории из samples: daily, monthly, yearly.
    /// Используется экраном «Параметры» (кнопка «восстановить историю»).
    pub fn rebuild_periods(&self) -> rusqlite::Result<()> {
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        tx.execute("DELETE FROM daily", [])?;
        tx.execute("DELETE FROM monthly", [])?;
        tx.execute("DELETE FROM yearly", [])?;
        // Группируем samples по локальному дню (ключ day_key, а не UTC-сутки).
        {
            let mut stmt = tx.prepare("SELECT ts, kwh, cost_rub FROM samples ORDER BY ts")?;
            let mut by_day: std::collections::BTreeMap<String, (f64, f64)> = Default::default();
            for row in stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
                let (ts, kwh, rub) = row?;
                by_day
                    .entry(day_key(ts))
                    .and_modify(|e| {
                        e.0 += kwh;
                        e.1 += rub;
                    })
                    .or_insert((kwh, rub));
            }
            drop(stmt);
            for (d, (kwh, rub)) in by_day {
                tx.execute(
                    "INSERT OR REPLACE INTO daily(date, kwh, rub) VALUES (?1, ?2, ?3)",
                    params![d, kwh, rub],
                )?;
            }
        }
        {
            let mut stmt = tx.prepare("SELECT date, kwh, rub FROM daily")?;
            let full: Vec<(String, f64, f64)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(stmt);
            let mut by_month: std::collections::BTreeMap<String, (f64, f64)> = Default::default();
            let mut by_year: std::collections::BTreeMap<String, (f64, f64)> = Default::default();
            for (date, kwh, rub) in full {
                let m = date[..7].to_string();
                let y = date[..4].to_string();
                by_month
                    .entry(m)
                    .and_modify(|e| {
                        e.0 += kwh;
                        e.1 += rub;
                    })
                    .or_insert((kwh, rub));
                by_year
                    .entry(y)
                    .and_modify(|e| {
                        e.0 += kwh;
                        e.1 += rub;
                    })
                    .or_insert((kwh, rub));
            }
            for (m, (kwh, rub)) in by_month {
                tx.execute("INSERT OR REPLACE INTO monthly(month, kwh, rub) VALUES (?1,?2,?3)", params![m, kwh, rub])?;
            }
            for (y, (kwh, rub)) in by_year {
                tx.execute("INSERT OR REPLACE INTO yearly(year, kwh, rub) VALUES (?1,?2,?3)", params![y, kwh, rub])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Компакция: сырые записи (gran=0) старше cutoff сворачиваются в минуты (gran=1),
    /// минуты старше minute_cutoff сворачиваются в часы (gran=2).
    /// Возвращает (свёрнуто_в_минуты, свёрнуто_в_часы).
    pub fn compact(&self, now_ts: i64, raw_retention_hours: u32) -> rusqlite::Result<(usize, usize)> {
        let raw_cutoff = now_ts - (raw_retention_hours as i64) * 3600;
        let minute_cutoff = now_ts - 31 * 86_400;
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        // Сырое -> минуты.
        let ins = tx.execute(
            "INSERT OR REPLACE INTO samples(ts, cpu_w, gpu_w, dc_w, ac_w, tariff, cost_rub, kwh, gran)
             SELECT (ts / 60) * 60,
                    AVG(cpu_w), AVG(gpu_w), AVG(dc_w), AVG(ac_w),
                    CASE WHEN SUM(kwh) > 0 THEN SUM(cost_rub) / SUM(kwh) ELSE AVG(tariff) END,
                    SUM(cost_rub), SUM(kwh), 1
             FROM samples
             WHERE gran = 0 AND ts < ?1
             GROUP BY (ts / 60) * 60",
            params![raw_cutoff],
        )?;
        tx.execute("DELETE FROM samples WHERE gran = 0 AND ts < ?1", params![raw_cutoff])?;
        // Минуты -> часы.
        let ins2 = tx.execute(
            "INSERT OR REPLACE INTO samples(ts, cpu_w, gpu_w, dc_w, ac_w, tariff, cost_rub, kwh, gran)
             SELECT (ts / 3600) * 3600,
                    AVG(cpu_w), AVG(gpu_w), AVG(dc_w), AVG(ac_w),
                    CASE WHEN SUM(kwh) > 0 THEN SUM(cost_rub) / SUM(kwh) ELSE AVG(tariff) END,
                    SUM(cost_rub), SUM(kwh), 2
             FROM samples
             WHERE gran = 1 AND ts < ?1
             GROUP BY (ts / 3600) * 3600",
            params![minute_cutoff],
        )?;
        tx.execute("DELETE FROM samples WHERE gran = 1 AND ts < ?1", params![minute_cutoff])?;
        // Сырые строки, оставшиеся сверх часового горизонта (защита от разрастания).
        tx.execute("DELETE FROM samples WHERE gran = 0 AND ts < ?1", params![raw_cutoff])?;
        tx.commit()?;
        Ok((ins, ins2))
    }

    /// Окно измерений для графиков (ts, ac_w, dc_w, cpu_w, gpu_w, kwh, cost_rub).
    pub fn series(&self, from_ts: i64, to_ts: i64, max_rows: usize) -> rusqlite::Result<Vec<SampleRow>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT ts, cpu_w, gpu_w, dc_w, ac_w, tariff, cost_rub, kwh, gran
             FROM samples WHERE ts >= ?1 AND ts <= ?2 ORDER BY ts LIMIT ?3",
        )?;
        let rows = stmt
            .query_map(params![from_ts, to_ts, max_rows as i64], |r| SampleRow::from_row(r))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Список закрытых дней (для экрана «История»).
    pub fn days(&self, limit: usize) -> rusqlite::Result<Vec<(String, Totals)>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT date, kwh, rub FROM daily ORDER BY date DESC LIMIT ?1")?;
        let rows = stmt
            .query_map(params![limit as i64], |r| Ok((r.get(0)?, Totals { kwh: r.get(1)?, rub: r.get(2)? })))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn months(&self, limit: usize) -> rusqlite::Result<Vec<(String, Totals)>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT month, kwh, rub FROM monthly ORDER BY month DESC LIMIT ?1")?;
        let rows = stmt
            .query_map(params![limit as i64], |r| Ok((r.get(0)?, Totals { kwh: r.get(1)?, rub: r.get(2)? })))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn years(&self, limit: usize) -> rusqlite::Result<Vec<(String, Totals)>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT year, kwh, rub FROM yearly ORDER BY year DESC LIMIT ?1")?;
        let rows = stmt
            .query_map(params![limit as i64], |r| Ok((r.get(0)?, Totals { kwh: r.get(1)?, rub: r.get(2)? })))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Настройки.
    pub fn set_setting(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute("INSERT OR REPLACE INTO settings(key, value) VALUES (?1, ?2)", params![key, value])?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> rusqlite::Result<Option<String>> {
        let c = self.conn.lock().unwrap();
        let v: Option<String> = c
            .query_row("SELECT value FROM settings WHERE key=?1", params![key], |r| r.get(0))
            .ok();
        Ok(v)
    }

    pub fn settings_all(&self) -> rusqlite::Result<Vec<(String, String)>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT key, value FROM settings ORDER BY key")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Идентификатор машины (HAL): UUID из SMBIOS Type 1 или MachineGuid.
    /// Хранится в таблице `machine` отдельно от `meta`, чтобы «сброс истории»
    /// не ломал привязку профиля к ПК.
    pub fn get_machine_id(&self) -> rusqlite::Result<Option<String>> {
        let c = self.conn.lock().unwrap();
        let v: Option<String> = c
            .query_row("SELECT id FROM machine ORDER BY first_seen_ts LIMIT 1", [], |r| r.get(0))
            .ok();
        Ok(v)
    }

    /// Зафиксировать machine_id: при первом вызове — вставка (first_seen_ts),
    /// иначе — обновление last_seen_ts.
    pub fn set_machine_id(&self, id: &str, ts: i64) -> rusqlite::Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT INTO machine(id, first_seen_ts, last_seen_ts) VALUES (?1, ?2, ?2)
             ON CONFLICT(id) DO UPDATE SET last_seen_ts = excluded.last_seen_ts",
            params![id, ts],
        )?;
        Ok(())
    }

    /// Сохранить снимок профиля железа (JSON инвентаря) для machine_id.
    pub fn save_profile(&self, machine_id: &str, scanned_ts: i64, profile_json: &str) -> rusqlite::Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT INTO hardware_profile(machine_id, scanned_ts, profile_json) VALUES (?1, ?2, ?3)
             ON CONFLICT(machine_id) DO UPDATE SET scanned_ts = excluded.scanned_ts,
                                                  profile_json = excluded.profile_json",
            params![machine_id, scanned_ts, profile_json],
        )?;
        Ok(())
    }

    /// Последний сохранённый профиль: (machine_id, scanned_ts, profile_json).
    pub fn load_profile(&self) -> rusqlite::Result<Option<(String, i64, String)>> {
        let c = self.conn.lock().unwrap();
        let v: Option<(String, i64, String)> = c
            .query_row(
                "SELECT machine_id, scanned_ts, profile_json FROM hardware_profile
                 ORDER BY scanned_ts DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok();
        Ok(v)
    }

    /// Удалить историю измерений (кнопка «сбросить историю»).
    pub fn clear_history(&self) -> rusqlite::Result<()> {
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        tx.execute("DELETE FROM samples", [])?;
        tx.execute("DELETE FROM daily", [])?;
        tx.execute("DELETE FROM monthly", [])?;
        tx.execute("DELETE FROM yearly", [])?;
        tx.execute("DELETE FROM meta", [])?;
        tx.commit()?;
        Ok(())
    }
}

/// unix-секунды ~ полудня даты "YYYY-MM-DD" (годность: точный старт считаем локально).
fn day_start_ts_from_key(date: &str) -> i64 {
    let parts: Vec<&str> = date.split('-').collect();
    if parts.len() != 3 {
        return 0;
    }
    let y: i64 = parts[0].parse().unwrap_or(0);
    let m: i64 = parts[1].parse().unwrap_or(1);
    let d: i64 = parts[2].parse().unwrap_or(1);
    match chrono::NaiveDate::from_ymd_opt(y as i32, m as u32, d as u32) {
        Some(dt) => {
            let ndt = dt.and_time(chrono::NaiveTime::from_hms_opt(12, 0, 0).unwrap());
            match chrono::Local.from_local_datetime(&ndt) {
                chrono::LocalResult::Single(t) => t.timestamp(),
                chrono::LocalResult::Ambiguous(a, _) => a.timestamp(),
                chrono::LocalResult::None => 0,
            }
        }
        None => 0,
    }
}

/// Полный путь к обязательным ключам настроек (для UI).
pub fn default_settings() -> Vec<(&'static str, String)> {
    let c = crate::settings::Config::default();
    vec![
        (KEY_TARIFF_SINGLE, c.tariff.single_price.to_string()),
        (KEY_TARIFF_MODE, "single".to_string()),
        (KEY_PRICE_T1, c.tariff.price_t1.to_string()),
        (KEY_PRICE_T2, c.tariff.price_t2.to_string()),
        (KEY_PRICE_T3, c.tariff.price_t3.to_string()),
        (KEY_PSU_EFF, c.psu_efficiency_pct.to_string()),
        (KEY_PSU_MODEL, c.psu_model.clone()),
        (KEY_PSU_CAPACITY_W, c.psu_capacity_w.to_string()),
        (KEY_BOARD_W, c.board_vrm_fans_w.to_string()),
        (KEY_EXT_W, c.monitor_periphery_w.to_string()),
        (KEY_MONITOR_W_PER_UNIT, c.monitor_w_per_unit.to_string()),
        (KEY_RAM_W_MODE, c.ram_w_mode.clone()),
        (KEY_RAM_W_MANUAL, c.ram_w_manual.to_string()),
        (KEY_POLL_MS, c.poll_interval_ms.to_string()),
        (KEY_WS_ADDR, c.ws_address.clone()),
        (KEY_RAW_RETENTION_H, c.raw_retention_hours.to_string()),
    ]
}
