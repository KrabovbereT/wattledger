//! WattLedger service: цикл измерения, накопление кВт·ч, запись в БД,
//! рассылка снимков по WebSocket для виджета.

// Сервис не имеет собственного окна: консольное подсистема давала бы чёрное окно
// при запуске из приложения/проводника. Логи — только в файл.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod sensors;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Local;
use serde::Serialize;
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

use wattledger_core::db::{default_settings, SampleRow, Storage, Totals};
use wattledger_core::energy;
use wattledger_core::model::{CpuSource, HwInventory, SourceStatus, Telemetry};
use wattledger_core::paths;
use wattledger_core::periods;
use wattledger_core::settings::{
    Config, KEY_BOARD_W, KEY_EXT_W, KEY_HW_PROBE_INTERVAL_S, KEY_MONITOR_W_PER_UNIT,
    KEY_MONITORS_COUNT, KEY_POLL_MS, KEY_PRICE_T1,
    KEY_PRICE_T2, KEY_PRICE_T3,
    KEY_PSU_CAPACITY_W, KEY_PSU_EFF, KEY_PSU_MODEL, KEY_RAW_RETENTION_H, KEY_RAM_W_MANUAL,
    KEY_RAM_W_MODE, KEY_REMOTE_ENABLED, KEY_REMOTE_PREFER, KEY_REMOTE_SOURCES,
    KEY_REMOTE_TIMEOUT_MS, KEY_TARIFF_MODE, KEY_TARIFF_SINGLE, KEY_WS_ADDR, KEY_ZONES,
};
use wattledger_core::tariff::{TariffMode, ZoneSpan};

/// Снимок для WebSocket: все поля Telemetry + накопительные итоги.
#[derive(Serialize)]
struct Snapshot {
    #[serde(flatten)]
    telemetry: Telemetry,
    kwh_total: f64,
    day_kwh: f64,
    day_rub: f64,
    prev_day_kwh: f64,
    prev_day_rub: f64,
    month_kwh: f64,
    month_rub: f64,
    year_kwh: f64,
    year_rub: f64,
    tariff: f64,
    price_rub_kwh: f64,
    system_uptime_sec: u64,
    uptime_sec: u64,
    uptime_str: String,
    cpu_source: String,
    gpu_source: String,
    /// Инвентарь оборудования (v1.6, additive): CPU/GPU/RAM/диски/сеть/плата/
    /// BIOS/система/мониторы/батарея + удалённые readings. None до первого probe.
    hardware: Option<HwInventory>,
    /// Статусы источников: id/label/status/reason/priority (v1.6, additive).
    sources: Vec<SourceStatus>,
    /// Unix-время последнего hardware probe (0 — ещё не было).
    hw_updated_ts: i64,
    /// Версия службы (CARGO_PKG_VERSION) — UI показывает её в titlebar/statusbar.
    version: String,
}

/// Время работы системы с момента загрузки (GetTickCount64, секунды).
/// v1.8: сбрасывается при перезагрузке; накопительный счётчик убран.
#[cfg(windows)]
fn system_uptime_sec() -> u64 {
    use windows::Win32::System::SystemInformation::GetTickCount64;
    unsafe { GetTickCount64() / 1000 }
}
#[cfg(not(windows))]
fn system_uptime_sec() -> u64 {
    0
}

/// Формат «X д HH:MM:SS» или «HH:MM:SS».
fn fmt_uptime(sec: u64) -> String {
    let d = sec / 86400;
    let h = (sec % 86400) / 3600;
    let m = (sec % 3600) / 60;
    let s = sec % 60;
    if d > 0 {
        format!("{d} д {h:02}:{m:02}:{s:02}")
    } else {
        format!("{h:02}:{m:02}:{s:02}")
    }
}

fn main() {
    let _ = paths::ensure_dirs();
    // Диагностический хук: паники пишутся в файл напрямую, в обход tracing.
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("[{}] {info}\n", Local::now());
        let path = paths::logs_dir().join("panic.txt");
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            use std::io::Write;
            let _ = f.write_all(msg.as_bytes());
        }
    }));
    init_logging();

    // SCM запускает службу с аргументом --service: диспетчер + handler управления.
    let as_service = std::env::args().any(|a| a == "--service");
    if as_service {
        #[cfg(windows)]
        {
            if let Err(e) = windows_mode::run() {
                tracing::error!("Служебный диспетчер завершился: {e}");
                std::process::exit(1);
            }
            return;
        }
        #[cfg(not(windows))]
        {
            tracing::error!("Режим службы поддержан только в Windows");
            std::process::exit(1);
        }
    }
    run_engine(None);
}

/// Лог в `%ProgramData%\WattLedger\logs\wattledger-service.log`.
/// Forget guards сохраняет поток сброса лога живым до выхода процесса.
fn init_logging() {
    let log_dir = paths::logs_dir();
    let file_appender = tracing_appender::rolling::never(&log_dir, "wattledger-service.log");
    let (non_blocking, _guard) = tracing_appender::non_blocking(file_appender);
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .with_writer(non_blocking)
        .init();
    std::mem::forget(_guard);
}

/// Главный цикл движка: сенсоры → интегратор → БД → broadcast.
/// `shutdown` — флаг graceful-остановки от Windows-службы (CTRL_STOP).
fn run_engine(shutdown: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("не удалось создать tokio runtime");

    let st = Arc::new(Storage::open_default().expect("не удалось открыть БД WattLedger"));
    let cfg = load_config(&st);
    // Общая конфигурация: WS-сервер обновляет её при set_config, цикл перечитывает каждый тик.
    let cfg_shared = Arc::new(Mutex::new(cfg.clone()));
    tracing::info!(
        "WattLedger service: старт. Тариф {} ₽/кВт·ч, КПД БП {}%, интервал {} мс, WS {}",
        cfg.tariff.single_price,
        cfg.psu_efficiency_pct,
        cfg.poll_interval_ms,
        cfg.ws_address
    );

    // WS-сервер: каждый тик рассылаем JSON всем подключённым клиентам.
    // Последний снимок храним отдельно: новый клиент получает его сразу при
    // подключении, не дожидаясь следующего тика движка (иначе при открытии UI
    // показывает протухшие/нулевые показания до первого Snapshot).
    let (tx, _rx0) = broadcast::channel::<String>(16);
    let last_snap: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    // Состояние оборудования для WS-клиентов: plain-данные (Send/Sync),
    // force — запрос на немедленный re-probe от команды refresh_hw.
    let hw_state: Arc<Mutex<sensors::hw::HwState>> =
        Arc::new(Mutex::new(sensors::hw::HwState::default()));
    rt.handle().spawn(ws_server(
        cfg.ws_address.clone(),
        tx.clone(),
        st.clone(),
        cfg_shared.clone(),
        last_snap.clone(),
        hw_state.clone(),
    ));

    let mut coll = sensors::Collectors::new();
    // Реестр источников живёт в потоке движка (probe редкий: раз в hw_probe_interval_s).
    let mut hw_registry = sensors::hw::SourceRegistry::new();
    let mut prev_ts = st.last_ts().unwrap_or(0);
    let mut kwh = st.total_kwh().unwrap_or(0.0);
    tracing::info!(
        "Возобновление: last_ts={prev_ts}, накоплено {:.4} кВт·ч (продолжаем счёт)",
        kwh
    );

    // v1.8: накопительный uptime убран — показываем время с момента загрузки.

    // Диагностический сторож живости движка (временно, для диагностики зависаний).
    let hb = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    spawn_watchdog(hb.clone());

    let mut ticks: u64 = 0;
    loop {
        if let Some(flag) = &shutdown {
            if flag.load(std::sync::atomic::Ordering::SeqCst) {
                tracing::info!("Команда остановки — движок закрывается");
                break;
            }
        }
        // Перечитываем конфигурацию каждый тик: WS-сервер обновляет её при set_config.
        let cfg = lock_dbg(&cfg_shared, "cfg@tick").clone();
        let ts = Local::now().timestamp();
        let dt = if prev_ts <= 0 {
            0.0
        } else {
            let raw = ts - prev_ts;
            if raw > 300 {
                tracing::warn!("Пропуск измерений: dt={raw} с, интегрируем только 300 с");
            }
            (raw.clamp(0, 300)) as f64
        };

        // Hardware probe: на старте (last_probe=None), по hw_probe_interval_s
        // или немедленно по команде refresh_hw (force).
        let force =
            lock_dbg(&hw_state, "hw@force")
                .force
                .swap(false, std::sync::atomic::Ordering::Relaxed);
        let inv: HwInventory = if hw_registry.due(&cfg, force) {
            let inv = sensors::hw::probe_all(
                &cfg,
                &coll.adl,
                coll.nvml.as_ref().map(|l| l as &dyn sensors::hw::SensorSource),
                coll.pdh.available,
                &mut hw_registry,
            );
            let mut g = lock_dbg(&hw_state, "hw@inv-write");
            g.inventory = inv.clone();
            g.sources = hw_registry.sources.clone();
            g.updated_ts = ts;
            drop(g);
            // Профиль железа: первый запуск или смена машины → сохранить.
            persist_machine_profile(&st, &inv, ts);
            inv
        } else {
            lock_dbg(&hw_state, "hw@inv-read").inventory.clone()
        };
        coll.refresh_plan(&inv);

        let t = coll.collect(ts, &cfg, &inv);
        let price = energy::price_at_ts(&cfg.tariff, ts);
        let (dkwh, dcost) = energy::integrate(t.ac_w, dt, ts, &cfg.tariff);
        kwh += dkwh;

        let row = SampleRow {
            ts,
            cpu_w: t.cpu.package_w,
            gpu_w: t.gpu_w(),
            dc_w: t.dc_w,
            ac_w: t.ac_w,
            tariff: price,
            cost_rub: dcost,
            kwh: dkwh,
            gran: 0,
        };
        if let Err(e) = st.insert_sample(&row) {
            tracing::error!("БД: вставка сэмпла: {e}");
        }
        if let Err(e) = st.set_last_ts(ts) {
            tracing::error!("БД: set_last_ts: {e}");
        }

        // Закрытие периодов на смене дня/месяца/года.
        if prev_ts > 0 {
            if periods::is_new_day(prev_ts, ts) {
                let key = periods::day_key(prev_ts);
                match st.close_day(&key) {
                    Ok(tot) => {
                        tracing::info!("Закрыт день {key}: {:.2} кВт·ч, {:.2} ₽", tot.kwh, tot.rub)
                    }
                    Err(e) => tracing::warn!("close_day({key}): {e}"),
                }
            }
            if periods::is_new_month(prev_ts, ts) {
                let key = periods::month_key(prev_ts);
                match st.close_month(&key) {
                    Ok(tot) => {
                        tracing::info!("Закрыт месяц {key}: {:.2} кВт·ч, {:.2} ₽", tot.kwh, tot.rub)
                    }
                    Err(e) => tracing::warn!("close_month({key}): {e}"),
                }
            }
            if periods::is_new_year(prev_ts, ts) {
                let key = periods::year_key(prev_ts);
                match st.close_year(&key) {
                    Ok(tot) => {
                        tracing::info!("Закрыт год {key}: {:.2} кВт·ч, {:.2} ₽", tot.kwh, tot.rub)
                    }
                    Err(e) => tracing::warn!("close_year({key}): {e}"),
                }
            }
        }

        // Еечасная компактация сырых рядов.
        ticks += 1;
        if ticks % 3600 == 0 {
            match st.compact(ts, cfg.raw_retention_hours) {
                Ok((removed, aggregated)) => {
                    tracing::info!("Компактация: удалено {removed}, агрегировано {aggregated}")
                }
                Err(e) => tracing::warn!("compact: {e}"),
            }
        }

        let day = st
            .day_totals(&periods::today_key())
            .unwrap_or(Totals { kwh: 0.0, rub: 0.0 });
        let prev_day = st
            .day_totals(&periods::yesterday_key())
            .unwrap_or(Totals { kwh: 0.0, rub: 0.0 });
        let month = st
            .month_totals(&periods::month_key(ts))
            .unwrap_or(Totals { kwh: 0.0, rub: 0.0 });
        let year = st
            .year_totals(&periods::year_key(ts))
            .unwrap_or(Totals { kwh: 0.0, rub: 0.0 });
        let up = system_uptime_sec();
        let cpu_src = cpu_source_label(&t.cpu.source).to_string();
        let gpu_src = gpu_source_label(&t);
        let cfg_snap = lock_dbg(&cfg_shared, "cfg@snap").clone();
        let hw_inv = Some(inv.clone());
        let srcs = lock_dbg(&hw_state, "hw@sources").sources.clone();
        let hw_ts2 = lock_dbg(&hw_state, "hw@hw_ts").updated_ts;
        let snap = Snapshot {
            telemetry: t,
            kwh_total: kwh,
            day_kwh: day.kwh,
            day_rub: day.rub,
            prev_day_kwh: prev_day.kwh,
            prev_day_rub: prev_day.rub,
            month_kwh: month.kwh,
            month_rub: month.rub,
            year_kwh: year.kwh,
            year_rub: year.rub,
            tariff: cfg_snap.tariff.single_price,
            price_rub_kwh: price,
            system_uptime_sec: up,
            uptime_sec: up,
            uptime_str: fmt_uptime(up),
            cpu_source: cpu_src,
            gpu_source: gpu_src,
            hardware: hw_inv,
            sources: srcs,
            hw_updated_ts: hw_ts2,
            version: env!("CARGO_PKG_VERSION").to_string(),
        };
        if let Ok(json) = serde_json::to_string(&snap) {
            *lock_dbg(&last_snap, "last_snap") = Some(json.clone());
            let _ = tx.send(json);
        }
        hb.store(ticks, std::sync::atomic::Ordering::Relaxed);

        prev_ts = ts;
        std::thread::sleep(Duration::from_millis(cfg.poll_interval_ms));
    }
}

/// WS-сервер: localhost-only, рассылка последнего снимка каждому клиенту
/// и ответы на JSON-команды (`history`, `get_config`, `set_config`).
async fn ws_server(
    addr: String,
    tx: broadcast::Sender<String>,
    st: Arc<Storage>,
    cfg_shared: Arc<Mutex<Config>>,
    last_snap: Arc<Mutex<Option<String>>>,
    hw_state: Arc<Mutex<sensors::hw::HwState>>,
) {
    let listener = match TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("WS: не удалось слушать {addr}: {e}");
            return;
        }
    };
    tracing::info!("WS-сервер слушает {addr}");
    loop {
        let (socket, peer) = match listener.accept().await {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!("WS accept: {e}");
                continue;
            }
        };
        let mut rx = tx.subscribe();
        let st = st.clone();
        let cfg_shared = cfg_shared.clone();
        let last_snap = last_snap.clone();
        let hw_state = hw_state.clone();
        tokio::spawn(async move {
            tracing::info!("WS: подключился клиент {peer}");
            let mut ws = match tokio_tungstenite::accept_async(socket).await {
                Ok(ws) => ws,
                Err(e) => {
                    tracing::warn!("WS: рукопожатие {peer} не удалось: {e}");
                    return;
                }
            };
            // Свежие показания при открытии UI: сразу шлём последний снимок.
            // Клон берём отдельным оператором, чтобы guard std-mutex не жил
            // через .await (future должна быть Send).
            let init_snap = lock_dbg(&last_snap, "last_snap@ws").clone();
            if let Some(s) = init_snap {
                if ws.send(Message::Text(s.into())).await.is_err() {
                    return;
                }
            }
            loop {
                tokio::select! {
                    j = rx.recv() => {
                        let mut latest = match j {
                            Ok(j) => j,
                            Err(_) => break,
                        };
                        // Отправляем только самый свежный снимок.
                        while let Ok(j2) = rx.try_recv() {
                            latest = j2;
                        }
                        if ws.send(Message::Text(latest.into())).await.is_err() {
                            break;
                        }
                    }
                    m = ws.next() => {
                        match m {
                            Some(Ok(Message::Text(txt))) => {
                                if let Some(resp) = handle_cmd(&txt, &st, &cfg_shared, &hw_state) {
                                    if ws.send(Message::Text(resp.into())).await.is_err() {
                                        break;
                                    }
                                }
                            }
                            Some(Ok(Message::Close(_))) | None => break,
                            Some(Ok(_)) => {}
                            Some(Err(e)) => {
                                tracing::warn!("WS {peer}: {e}");
                                break;
                            }
                        }
                    }
                }
            }
            tracing::info!("WS: клиент {peer} отключился");
        });
    }
}

/// Разрешённые ключи настроек, которые UI может менять через set_config.
const ALLOWED_KEYS: [&str; 23] = [
    KEY_TARIFF_SINGLE,
    KEY_TARIFF_MODE,
    KEY_PRICE_T1,
    KEY_PRICE_T2,
    KEY_PRICE_T3,
    KEY_ZONES,
    KEY_PSU_EFF,
    KEY_PSU_MODEL,
    KEY_PSU_CAPACITY_W,
    KEY_BOARD_W,
    KEY_EXT_W,
    KEY_MONITOR_W_PER_UNIT,
    KEY_MONITORS_COUNT,
    KEY_RAM_W_MODE,
    KEY_RAM_W_MANUAL,
    KEY_POLL_MS,
    KEY_RAW_RETENTION_H,
    KEY_WS_ADDR,
    KEY_REMOTE_ENABLED,
    KEY_REMOTE_SOURCES,
    KEY_REMOTE_TIMEOUT_MS,
    KEY_REMOTE_PREFER,
    KEY_HW_PROBE_INTERVAL_S,
];

/// Ответ на команду клиента. Возвращает JSON-ответ; неизвестная команда — None.
fn handle_cmd(
    txt: &str,
    st: &Arc<Storage>,
    cfg_shared: &Arc<Mutex<Config>>,
    hw_state: &Arc<Mutex<sensors::hw::HwState>>,
) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(txt).ok()?;
    let cmd = v.get("cmd").and_then(|c| c.as_str()).unwrap_or("");
    match cmd {
        "history" => {
            let hours = v.get("hours").and_then(|h| h.as_i64()).unwrap_or(24);
            let buckets = v.get("buckets").and_then(|b| b.as_i64()).unwrap_or(48);
            let now = Local::now().timestamp();
            match st.history_buckets(now, hours, buckets) {
                Ok(b) => Some(
                    serde_json::json!({"type": "history", "hours": hours, "buckets": b}).to_string(),
                ),
                Err(e) => {
                    tracing::warn!("WS history: {e}");
                    Some(
                        serde_json::json!({"type": "error", "message": e.to_string()}).to_string(),
                    )
                }
            }
        }
        // Списки закрытых периодов для вкладки «История» (день/месяц/год) + итоги.
        "history_list" => {
            let days_n = v.get("days").and_then(|d| d.as_i64()).unwrap_or(31).clamp(1, 120) as usize;
            let months_n = v.get("months").and_then(|m| m.as_i64()).unwrap_or(12).clamp(1, 36) as usize;
            let years_n = v.get("years").and_then(|y| y.as_i64()).unwrap_or(3).clamp(1, 12) as usize;
            let row = |key: String, t: Totals| serde_json::json!({ "key": key, "kwh": t.kwh, "rub": t.rub });
            let days = st.days(days_n).unwrap_or_default();
            let months = st.months(months_n).unwrap_or_default();
            let years = st.years(years_n).unwrap_or_default();
            let today = st.day_totals(&periods::today_key()).unwrap_or_default();
            let yesterday = st.day_totals(&periods::yesterday_key()).unwrap_or_default();
            let prev_month = st.month_totals(&periods::prev_month_key()).unwrap_or_default();
            let prev_year = st.year_totals(&periods::prev_year_key()).unwrap_or_default();
            Some(
                serde_json::json!({
                    "type": "history_list",
                    "days": days.iter().map(|(d, t)| row(d.clone(), *t)).collect::<Vec<_>>(),
                    "months": months.iter().map(|(m, t)| row(m.clone(), *t)).collect::<Vec<_>>(),
                    "years": years.iter().map(|(y, t)| row(y.clone(), *t)).collect::<Vec<_>>(),
                    "today_key": periods::today_key(),
                    "today": { "kwh": today.kwh, "rub": today.rub },
                    "yesterday": { "kwh": yesterday.kwh, "rub": yesterday.rub },
                    "prev_month": { "kwh": prev_month.kwh, "rub": prev_month.rub },
                    "prev_year": { "kwh": prev_year.kwh, "rub": prev_year.rub },
                })
                .to_string(),
            )
        }
        // Полные итоги (день/пред.день/месяц/год/всего) + тариф + uptime.
        "totals" | "status" => {
            let now = Local::now().timestamp();
            let day = st.day_totals(&periods::today_key()).unwrap_or_default();
            let yesterday = st.day_totals(&periods::yesterday_key()).unwrap_or_default();
            let month = st.month_totals(&periods::month_key(now)).unwrap_or_default();
            let prev_month = st.month_totals(&periods::prev_month_key()).unwrap_or_default();
            let year = st.year_totals(&periods::year_key(now)).unwrap_or_default();
            let prev_year = st.year_totals(&periods::prev_year_key()).unwrap_or_default();
            let cfg = cfg_shared.lock().unwrap().clone();
            let up = system_uptime_sec();
            Some(
                serde_json::json!({
                    "type": "totals",
                    "day_kwh": day.kwh, "day_rub": day.rub,
                    "kwh_total": st.total_kwh().unwrap_or(0.0),
                    "prev_day_kwh": yesterday.kwh, "prev_day_rub": yesterday.rub,
                    "month_kwh": month.kwh, "month_rub": month.rub,
                    "prev_month_kwh": prev_month.kwh, "prev_month_rub": prev_month.rub,
                    "year_kwh": year.kwh, "year_rub": year.rub,
                    "prev_year_kwh": prev_year.kwh, "prev_year_rub": prev_year.rub,
                    "tariff": cfg.tariff.single_price,
                    "price_rub_kwh": energy::price_at_ts(&cfg.tariff, now),
                    "system_uptime_sec": up, "uptime_sec": up, "uptime_str": fmt_uptime(up),
                })
                .to_string(),
            )
        }
        // Инвентарь оборудования + статусы источников (вкладка «Оборудование»).
        "hw_inventory" => {
            let g = lock_dbg(&hw_state, "hw@cmd-inv");
            Some(
                serde_json::json!({
                    "type": "hw_inventory",
                    "hardware": g.inventory,
                    "sources": g.sources,
                    "updated_ts": g.updated_ts,
                })
                .to_string(),
            )
        }
        // Запрос немедленного re-probe: движок выполнит его на следующем тике.
        "refresh_hw" => {
            lock_dbg(&hw_state, "hw@cmd-force")
                .force
                .store(true, std::sync::atomic::Ordering::Relaxed);
            Some(serde_json::json!({"type": "refresh_hw", "ok": true}).to_string())
        }
        "get_config" | "settings_get" => {
            let cfg = lock_dbg(&cfg_shared, "cfg@cmd-get").clone();
            let map = config_map(&cfg);
            Some(serde_json::json!({"type": "config", "settings": map}).to_string())
        }
        "set_config" => {
            let fields = v.get("settings").and_then(|s| s.as_object());
            let mut applied = 0usize;
            if let Some(fields) = fields {
                for (k, val) in fields {
                    if ALLOWED_KEYS.contains(&k.as_str()) && val.is_string() {
                        let v = val.as_str().unwrap();
                        match st.set_setting(k, v) {
                            Ok(()) => applied += 1,
                            Err(e) => tracing::warn!("WS set_config {k}: {e}"),
                        }
                    }
                }
            }
            // Перезагрузить и проверить: load_config валидирует и откатывает к дефолтам.
            let cfg = load_config(st);
            *lock_dbg(&cfg_shared, "cfg@cmd-set") = cfg;
            tracing::info!("WS: применено {applied} настроек из UI");
            Some(serde_json::json!({"type": "config_applied", "applied": applied}).to_string())
        }
        _ => None,
    }
}

/// Текущая конфигурация → карта ключ→строка (для вкладки «Настройки» UI).
fn config_map(cfg: &Config) -> serde_json::Map<String, serde_json::Value> {
    let mut m = serde_json::Map::new();
    let mut put = |k: &str, v: String| {
        m.insert(k.to_string(), serde_json::Value::String(v));
    };
    put(KEY_TARIFF_SINGLE, cfg.tariff.single_price.to_string());
    put(
        KEY_TARIFF_MODE,
        match cfg.tariff.mode {
            TariffMode::Single => "single".to_string(),
            TariffMode::Zones => "zones".to_string(),
        },
    );
    put(KEY_PRICE_T1, cfg.tariff.price_t1.to_string());
    put(KEY_PRICE_T2, cfg.tariff.price_t2.to_string());
    put(KEY_PRICE_T3, cfg.tariff.price_t3.to_string());
    put(
        KEY_ZONES,
        serde_json::to_string(&cfg.tariff.spans).unwrap_or_default(),
    );
    put(KEY_PSU_EFF, cfg.psu_efficiency_pct.to_string());
    put(KEY_PSU_MODEL, cfg.psu_model.clone());
    put(KEY_PSU_CAPACITY_W, cfg.psu_capacity_w.to_string());
    put(KEY_BOARD_W, cfg.board_vrm_fans_w.to_string());
    put(KEY_EXT_W, cfg.monitor_periphery_w.to_string());
    put(KEY_MONITOR_W_PER_UNIT, cfg.monitor_w_per_unit.to_string());
    put(KEY_MONITORS_COUNT, cfg.monitors_count.to_string());
    put(KEY_RAM_W_MODE, cfg.ram_w_mode.clone());
    put(KEY_RAM_W_MANUAL, cfg.ram_w_manual.to_string());
    put(KEY_POLL_MS, cfg.poll_interval_ms.to_string());
    put(KEY_RAW_RETENTION_H, cfg.raw_retention_hours.to_string());
    put(KEY_WS_ADDR, cfg.ws_address.clone());
    put(KEY_REMOTE_ENABLED, cfg.remote_enabled.to_string());
    put(KEY_REMOTE_SOURCES, cfg.remote_sources.join(","));
    put(KEY_REMOTE_TIMEOUT_MS, cfg.remote_timeout_ms.to_string());
    put(KEY_REMOTE_PREFER, cfg.remote_prefer.to_string());
    put(KEY_HW_PROBE_INTERVAL_S, cfg.hw_probe_interval_s.to_string());
    m
}

/// Настройки из таблицы settings; при первом запуске seeds значения по умолчанию.
/// Сохраняет machine_id и профиль железа в SQLite при первом запуске или
/// смене машины. Профиль ключуется по machine_id — данные разных ПК не
/// смешиваются; при повторных probe с тем же id ничего не пишется.
fn persist_machine_profile(st: &Storage, inv: &HwInventory, ts: i64) {
    let mid = inv.ident.machine_id.trim();
    if mid.is_empty() {
        return;
    }
    let prev = st
        .get_machine_id()
        .unwrap_or_default()
        .unwrap_or_default();
    if prev == mid {
        return;
    }
    let first = prev.is_empty();
    if let Err(e) = st.set_machine_id(mid, ts) {
        tracing::error!("БД: machine_id: {e}");
        return;
    }
    match serde_json::to_string(inv) {
        Ok(json) => match st.save_profile(mid, ts, &json) {
            Ok(()) => tracing::info!(
                "Профиль железа сохранён (machine_id={mid}{}).",
                if first {
                    ", первый запуск"
                } else {
                    ", смена машины"
                }
            ),
            Err(e) => tracing::error!("БД: hardware_profile: {e}"),
        },
        Err(e) => tracing::error!("Сериализация профиля железа: {e}"),
    }
}

fn load_config(st: &Storage) -> Config {
    for (k, v) in default_settings() {
        if st.get_setting(k).ok().flatten().is_none() {
            let _ = st.set_setting(k, &v);
        }
    }
    let g = |key: &str| st.get_setting(key).ok().flatten();
    let mut cfg = Config::default();
    if let Some(v) = g(KEY_TARIFF_SINGLE) {
        if let Ok(x) = v.parse::<f64>() {
            cfg.tariff.single_price = x;
        }
    }
    if let Some(v) = g(KEY_TARIFF_MODE) {
        cfg.tariff.mode = if v.eq_ignore_ascii_case("zones") {
            TariffMode::Zones
        } else {
            TariffMode::Single
        };
    }
    if let Some(v) = g(KEY_PRICE_T1) {
        if let Ok(x) = v.parse::<f64>() {
            cfg.tariff.price_t1 = x;
        }
    }
    if let Some(v) = g(KEY_PRICE_T2) {
        if let Ok(x) = v.parse::<f64>() {
            cfg.tariff.price_t2 = x;
        }
    }
    if let Some(v) = g(KEY_PRICE_T3) {
        if let Ok(x) = v.parse::<f64>() {
            cfg.tariff.price_t3 = x;
        }
    }
    if let Some(v) = g(KEY_ZONES) {
        if let Ok(spans) = serde_json::from_str::<Vec<ZoneSpan>>(&v) {
            cfg.tariff.spans = spans;
        }
    }
    if let Some(v) = g(KEY_PSU_EFF) {
        if let Ok(x) = v.parse::<f64>() {
            cfg.psu_efficiency_pct = x;
        }
    }
    if let Some(v) = g(KEY_PSU_MODEL) {
        cfg.psu_model = v;
    }
    if let Some(v) = g(KEY_PSU_CAPACITY_W) {
        if let Ok(x) = v.parse::<f64>() {
            cfg.psu_capacity_w = x;
        }
    }
    if let Some(v) = g(KEY_BOARD_W) {
        if let Ok(x) = v.parse::<f64>() {
            cfg.board_vrm_fans_w = x;
        }
    }
    if let Some(v) = g(KEY_EXT_W) {
        if let Ok(x) = v.parse::<f64>() {
            cfg.monitor_periphery_w = x;
        }
    }
    if let Some(v) = g(KEY_MONITOR_W_PER_UNIT) {
        if let Ok(x) = v.parse::<f64>() {
            cfg.monitor_w_per_unit = x;
        }
    }
    if let Some(v) = g(KEY_MONITORS_COUNT) {
        if let Ok(x) = v.parse::<u32>() {
            cfg.monitors_count = x;
        }
    }
    if let Some(v) = g(KEY_RAM_W_MODE) {
        cfg.ram_w_mode = v;
    }
    if let Some(v) = g(KEY_RAM_W_MANUAL) {
        if let Ok(x) = v.parse::<f64>() {
            cfg.ram_w_manual = x;
        }
    }
    if let Some(v) = g(KEY_POLL_MS) {
        if let Ok(x) = v.parse::<u64>() {
            // Защита от повреждённого/устаревшего значения в БД: движок не должен
            // «засыпать» на часы из-за единственного испорченного ключа.
            cfg.poll_interval_ms = x.clamp(200, 60_000);
        }
    }
    if let Some(v) = g(KEY_WS_ADDR) {
        cfg.ws_address = v;
    }
    if let Some(v) = g(KEY_RAW_RETENTION_H) {
        if let Ok(x) = v.parse::<u32>() {
            cfg.raw_retention_hours = x;
        }
    }
    // v1.6: удалённые источники и интервал hardware probe.
    if let Some(v) = g(KEY_REMOTE_ENABLED) {
        cfg.remote_enabled = v.eq_ignore_ascii_case("true") || v == "1";
    }
    if let Some(v) = g(KEY_REMOTE_SOURCES) {
        cfg.remote_sources = v
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    if let Some(v) = g(KEY_REMOTE_TIMEOUT_MS) {
        if let Ok(x) = v.parse::<u64>() {
            cfg.remote_timeout_ms = x;
        }
    }
    if let Some(v) = g(KEY_REMOTE_PREFER) {
        cfg.remote_prefer = v.eq_ignore_ascii_case("true") || v == "1";
    }
    if let Some(v) = g(KEY_HW_PROBE_INTERVAL_S) {
        if let Ok(x) = v.parse::<u64>() {
            cfg.hw_probe_interval_s = x;
        }
    }
    if let Err(e) = cfg.validate() {
        tracing::warn!("Настройки невалидны ({e}) — используем значения по умолчанию");
        cfg = Config::default();
    }
    cfg
}

/// Диагностическая блокировка: ждёт через try_lock и логирует, на каком
/// mutexе поток стоит (не чаще раза в секунду на имя). Временная, для
/// диагностики зависаний движка v1.6.
fn lock_dbg<'a, T>(m: &'a std::sync::Mutex<T>, name: &'static str) -> std::sync::MutexGuard<'a, T> {
    static LAST_WARN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    loop {
        match m.try_lock() {
            Ok(g) => return g,
            Err(_) => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                let last = LAST_WARN.load(std::sync::atomic::Ordering::Relaxed);
                if now.saturating_sub(last) > 1000 {
                    LAST_WARN.store(now, std::sync::atomic::Ordering::Relaxed);
                    tracing::warn!("LOCK WAIT: {name}");
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
}

/// Фоновый сторож: если движок не тикает дольше 8 с — пишет WATCHDOG в лог.
fn spawn_watchdog(hb: std::sync::Arc<std::sync::atomic::AtomicU64>) {
    std::thread::spawn(move || {
        let mut last_beat: u64 = 0;
        let mut stale_s: u64 = 0;
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let n = hb.load(std::sync::atomic::Ordering::Relaxed);
            if n != last_beat {
                last_beat = n;
                stale_s = 0;
            } else {
                stale_s += 2;
                if stale_s >= 8 && stale_s % 10 == 0 {
                    tracing::error!("WATCHDOG: движок не тикает уже {stale_s} с");
                }
            }
        }
    });
}

fn cpu_source_label(s: &CpuSource) -> &'static str {
    match s {
        CpuSource::Estimate => "оценка",
        CpuSource::Rapl => "RAPL",
        CpuSource::Smu => "SMU",
        CpuSource::Windows => "Windows (PDH)",
        CpuSource::Adl2 => "AMD ADL",
    }
}

fn gpu_source_label(t: &Telemetry) -> String {
    match t.gpu.first() {
        Some(g) => g.source.label_ru().to_string(),
        None => "GPU не обнаружен".to_string(),
    }
}

/// Режим Windows-службы: диспетчер SCM, handler управления, статусы.
/// Запускается аргументом --service (прописан в BinaryPathName службы).
#[cfg(windows)]
mod windows_mode {
    use std::ffi::OsString;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use windows_service::define_windows_service;
    use windows_service::service::{
        ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
        ServiceType,
    };
    use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
    use windows_service::service_dispatcher;

    use crate::run_engine;

    /// Имя зарегистрированной службы (New-Service / sc create).
    const SERVICE_NAME: &str = "WattLedgerService";

    define_windows_service!(ffi_service_main, service_main);

    /// Блокирующая регистрация диспетчера; service_main вызывается SCM
    /// на фоновом потоке после успешного старта.
    pub fn run() -> windows_service::Result<()> {
        service_dispatcher::start(SERVICE_NAME, ffi_service_main)
    }

    fn status(state: ServiceState, checkpoint: u32) -> ServiceStatus {
        ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
            exit_code: ServiceExitCode::Win32(0),
            process_id: Some(std::process::id()),
            checkpoint,
            wait_hint: Duration::from_secs(10),
        }
    }

    fn service_main(_args: Vec<OsString>) {
        tracing::info!("WattLedger: SCM запустил службу (режим --service)");
        let shutdown = Arc::new(AtomicBool::new(false));
        let handler = match service_control_handler::register(SERVICE_NAME, {
            let flag = shutdown.clone();
            move |control| match control {
                ServiceControl::Stop | ServiceControl::Shutdown => {
                    flag.store(true, Ordering::SeqCst);
                    ServiceControlHandlerResult::NoError
                }
                ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
                _ => ServiceControlHandlerResult::NotImplemented,
            }
        }) {
            Ok(h) => h,
            Err(e) => {
                tracing::error!("Регистрация handler управления: {e}");
                return;
            }
        };
        let _ = handler.set_service_status(status(ServiceState::StartPending, 0));

        // Движок — на отдельном потоке; здесь крутим статусы для SCM.
        let eng = shutdown.clone();
        std::thread::spawn(move || run_engine(Some(eng)));

        let _ = handler.set_service_status(status(ServiceState::Running, 0));
        let mut checkpoint: u32 = 0;
        while !shutdown.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(500));
            checkpoint = checkpoint.wrapping_add(1);
            let _ = handler.set_service_status(status(ServiceState::Running, checkpoint));
        }
        tracing::info!("WattLedger: служба остановлена (STOPPED)");
        let _ = handler.set_service_status(status(ServiceState::Stopped, 0));
    }
}
