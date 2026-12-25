use serde::{Deserialize, Serialize};

use crate::power::DEFAULT_PSU_EFFICIENCY;
use crate::tariff::Tariff;

/// Ключи настроек (таблица settings(key, value)).
pub const KEY_TARIFF_SINGLE: &str = "tariff_single_rub_per_kwh";
pub const KEY_TARIFF_MODE: &str = "tariff_mode";
pub const KEY_PRICE_T1: &str = "price_t1";
pub const KEY_PRICE_T2: &str = "price_t2";
pub const KEY_PRICE_T3: &str = "price_t3";
pub const KEY_ZONES: &str = "zones_spans";
pub const KEY_PSU_EFF: &str = "psu_efficiency_pct";
pub const KEY_PSU_MODEL: &str = "psu_model";
pub const KEY_PSU_CAPACITY_W: &str = "psu_capacity_w";
pub const KEY_BOARD_W: &str = "board_vrm_fans_w";
pub const KEY_EXT_W: &str = "monitor_periphery_w";
pub const KEY_MONITOR_W_PER_UNIT: &str = "monitor_w_per_unit";
/// Ручное число мониторов; 0 = авто-детект службой.
pub const KEY_MONITORS_COUNT: &str = "monitors_count";
pub const KEY_RAM_W_MODE: &str = "ram_w_mode";
pub const KEY_RAM_W_MANUAL: &str = "ram_w_manual";
pub const KEY_POLL_MS: &str = "poll_interval_ms";
pub const KEY_WS_ADDR: &str = "ws_address";
pub const KEY_RAW_RETENTION_H: &str = "raw_retention_hours";
pub const KEY_LAST_TS: &str = "last_sample_ts";
/// Удалённые источники (LibreHardwareMonitor): по умолчанию выключены.
pub const KEY_REMOTE_ENABLED: &str = "remote_enabled";
/// Список удалённых источников: "lhm:http://host:8085/data.json,wmi:host" и т.п.
pub const KEY_REMOTE_SOURCES: &str = "remote_sources";
/// Таймаут удалённых источников, мс (сеть не должна вешать цикл измерений).
pub const KEY_REMOTE_TIMEOUT_MS: &str = "remote_timeout_ms";
/// Prefer remote: ставить удалённые источники выше локальных (по умолчанию нет).
pub const KEY_REMOTE_PREFER: &str = "remote_prefer";
/// Интервал повторного probe источников, с (по умолчанию 300).
pub const KEY_HW_PROBE_INTERVAL_S: &str = "hw_probe_interval_s";

/// Настройки приложения (то, что редактируется на экране «Параметры»).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub tariff: Tariff,
    /// КПД блока питания, %.
    pub psu_efficiency_pct: f64,
    /// Модель блока питания (для экрана «Компоненты»).
    pub psu_model: String,
    /// Номинальная мощность блока питания, Вт.
    pub psu_capacity_w: f64,
    /// Board/VRM/Fans по умолчанию, Вт.
    pub board_vrm_fans_w: f64,
    /// Периферия без мониторов (клавиатура, мышь, колонки и т.п.), Вт.
    pub monitor_periphery_w: f64,
    /// Вт на один монитор (число мониторов определяется автоматически).
    pub monitor_w_per_unit: f64,
    /// Ручное число мониторов (0 = авто-детект). Служба в Session 0 не видит
    /// десктоп, поэтому пользователь может задать счётчик вручную в настройках.
    pub monitors_count: u32,
    /// Режим мощности ОЗУ: "auto" (модель DDR4/DDR5) или "manual".
    pub ram_w_mode: String,
    /// Ручное значение Вт для ОЗУ.
    pub ram_w_manual: f64,
    /// Интервал опроса, мс.
    pub poll_interval_ms: u64,
    /// Адрес WebSocket: только localhost.
    pub ws_address: String,
    /// Сколько часов хранить сырые 1-секундные ряды.
    pub raw_retention_hours: u32,
    /// Удалённые источники включены (по умолчанию выключены: сеть — только по явному включению).
    pub remote_enabled: bool,
    /// Список удалённых источников (строки вида "lhm:http://host:8085/data.json" / "wmi:host").
    pub remote_sources: Vec<String>,
    /// Таймаут удалённых источников, мс.
    pub remote_timeout_ms: u64,
    /// Ставить удалённые источники выше локальных (по умолчанию локальные приоритетнее).
    pub remote_prefer: bool,
    /// Интервал повторного probe источников, с.
    pub hw_probe_interval_s: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            tariff: Tariff::default(),
            psu_efficiency_pct: DEFAULT_PSU_EFFICIENCY,
            psu_model: "80+ Gold 750W".to_string(),
            psu_capacity_w: 750.0,
            board_vrm_fans_w: 35.0,
            monitor_periphery_w: 45.0,
            monitor_w_per_unit: 25.0,
            monitors_count: 0,
            ram_w_mode: "auto".to_string(),
            ram_w_manual: 3.0,
            poll_interval_ms: 1000,
            ws_address: "127.0.0.1:8765".to_string(),
            raw_retention_hours: 48,
            remote_enabled: false,
            remote_sources: Vec::new(),
            remote_timeout_ms: 1500,
            remote_prefer: false,
            hw_probe_interval_s: 300,
        }
    }
}

impl Config {
    /// Проверка настроек перед применением.
    pub fn validate(&self) -> Result<(), String> {
        if self.psu_efficiency_pct < 50.0 || self.psu_efficiency_pct > 99.0 {
            return Err(String::from("КПД блока питания должен быть в диапазоне 50..99 %"));
        }
        if self.psu_capacity_w < 0.0 || self.psu_capacity_w > 5000.0 {
            return Err("Мощность блока питания должна быть 0..5000 Вт".to_string());
        }
        if self.psu_model.len() > 120 {
            return Err("Название блока питания слишком длинное".to_string());
        }
        if self.board_vrm_fans_w < 0.0 || self.board_vrm_fans_w > 500.0 {
            return Err("Board/VRM/Fans должен быть 0..500 Вт".to_string());
        }
        if self.monitor_periphery_w < 0.0 || self.monitor_periphery_w > 1000.0 {
            return Err("Периферия должна быть 0..1000 Вт".to_string());
        }
        if self.monitor_w_per_unit < 0.0 || self.monitor_w_per_unit > 500.0 {
            return Err("Вт на монитор должны быть 0..500 Вт".to_string());
        }
        if self.monitors_count > 64 {
            return Err("Число мониторов не может быть больше 64".to_string());
        }
        if self.poll_interval_ms < 200 || self.poll_interval_ms > 60_000 {
            return Err("Интервал опроса должен быть в диапазоне 200..60000 мс".to_string());
        }
        let addr = self.ws_address.to_lowercase();
        if !addr.starts_with("127.0.0.1:") && !addr.starts_with("localhost:") {
            return Err("WebSocket-адрес должен быть только локальным (127.0.0.1)".to_string());
        }
        if self.remote_timeout_ms < 100 || self.remote_timeout_ms > 60_000 {
            return Err("Таймаут удалённых источников должен быть 100..60000 мс".to_string());
        }
        if self.hw_probe_interval_s < 30 || self.hw_probe_interval_s > 86_400 {
            return Err("Интервал повторного probe должен быть 30..86400 с".to_string());
        }
        for s in &self.remote_sources {
            if s.len() > 300 {
                return Err("Строка удалённого источника слишком длинная".to_string());
            }
        }
        self.tariff.validate()?;
        Ok(())
    }
}
