use chrono::{DateTime, Datelike, Days, Local, LocalResult, NaiveDate, TimeZone};

/// Ключ дня: "2026-12-19".
pub fn day_key(ts: i64) -> String {
    match Local.timestamp_opt(ts, 0) {
        LocalResult::Single(dt) => dt.format("%Y-%m-%d").to_string(),
        _ => naive_from_utc(ts).format("%Y-%m-%d").to_string(),
    }
}

/// Ключ месяца: "2026-12".
pub fn month_key(ts: i64) -> String {
    match Local.timestamp_opt(ts, 0) {
        LocalResult::Single(dt) => dt.format("%Y-%m").to_string(),
        _ => naive_from_utc(ts).format("%Y-%m").to_string(),
    }
}

/// Ключ года: "2026".
pub fn year_key(ts: i64) -> String {
    match Local.timestamp_opt(ts, 0) {
        LocalResult::Single(dt) => dt.format("%Y").to_string(),
        _ => naive_from_utc(ts).format("%Y").to_string(),
    }
}

fn naive_from_utc(ts: i64) -> NaiveDate {
    NaiveDate::from_ymd_opt(1970, 1, 1)
        .unwrap()
        .checked_add_days(Days::new(ts.max(0) as u64))
        .unwrap()
}

/// unix-секунда -> локальная метка. Для корректного ts `latest()` всегда Some.
fn local_from_ts(ts: i64) -> DateTime<Local> {
    Local.timestamp_opt(ts, 0).latest().unwrap()
}

/// Начало локального дня для метки ts (unix-секунды).
pub fn local_day_start(ts: i64) -> i64 {
    let dt = local_from_ts(ts);
    let start_of_day = dt
        .date_naive()
        .and_time(chrono::NaiveTime::from_hms_opt(0, 0, 0).unwrap());
    // Для переходов DST берём самый ранний вариант (LocalResult::Ambiguous -> earlier).
    match Local.from_local_datetime(&start_of_day) {
        LocalResult::Single(t) => t.timestamp(),
        LocalResult::Ambiguous(early, _late) => early.timestamp(),
        LocalResult::None => ts,
    }
}

/// Сменился ли день между двумя метками.
pub fn is_new_day(prev_ts: i64, ts: i64) -> bool {
    day_key(prev_ts) != day_key(ts)
}

pub fn is_new_month(prev_ts: i64, ts: i64) -> bool {
    month_key(prev_ts) != month_key(ts)
}

pub fn is_new_year(prev_ts: i64, ts: i64) -> bool {
    year_key(prev_ts) != year_key(ts)
}

/// Сколько суток осталось в году от метки (включая текущую).
pub fn days_left_in_year(ts: i64) -> f64 {
    let dt = local_from_ts(ts);
    let year = dt.year();
    let dec31 = NaiveDate::from_ymd_opt(year, 12, 31).unwrap();
    let end = dec31.and_time(chrono::NaiveTime::from_hms_opt(23, 59, 59).unwrap());
    let end_dt = Local.from_local_datetime(&end).latest().unwrap();
    let secs = end_dt.timestamp() - ts;
    (secs as f64 / 86_400.0).max(0.0)
}

/// Сегодняшняя дата (локально).
pub fn today_key() -> String {
    let now = Local::now();
    now.format("%Y-%m-%d").to_string()
}

pub fn yesterday_key() -> String {
    let today = Local::now().date_naive();
    match today.checked_sub_days(Days::new(1)) {
        Some(d) => d.format("%Y-%m-%d").to_string(),
        None => today.format("%Y-%m-%d").to_string(),
    }
}

pub fn current_month_key() -> String {
    Local::now().format("%Y-%m").to_string()
}

pub fn prev_month_key() -> String {
    let now = Local::now();
    let (y, m) = (now.year(), now.month());
    if m == 1 {
        format!("{}-12", y - 1)
    } else {
        format!("{}-{:02}", y, m - 1)
    }
}

pub fn current_year_key() -> String {
    Local::now().format("%Y").to_string()
}

pub fn prev_year_key() -> String {
    (Local::now().year() - 1).to_string()
}
