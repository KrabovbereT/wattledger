//! WattLedger Core — ядро энергоучёта.
//!
//! Здесь живут: модель telemetry (JSON-схема IPC), формулы DC -> AC,
//! интегрирование kWh, тарифы и зоны Т1/Т2/Т3, хранилище истории (SQLite),
//! настройки и пути данных.
//!
//! Формулы (спецификация продукта, дословно):
//!   DC  = CPU Package + GPU Board + RAM + Disks + NIC + Board/VRM/Fans
//!   AC  = DC / PSU_Efficiency + External (монитор и периферия)
//!   kWh += AC_W * dt_sec / 3_600_000
//!   cost = kWh * tariff_rub_per_kwh

pub mod db;
pub mod energy;
pub mod model;
pub mod paths;
pub mod periods;
pub mod power;
pub mod settings;
pub mod tariff;

pub use model::*;
pub use power::{ac_watts, cost_rub, dc_watts, kwh_delta, price_per_hour_w};
pub use tariff::{Tariff, TariffMode, Zone};
