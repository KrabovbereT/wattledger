//! Количество активных мониторов (Win32). Используется для расчёта
//! периферии: AC += monitors_count × monitor_w_per_unit.

/// Число мониторов рабочего стола. Ошибка или headless-сессия (служба в
/// Session 0, где десктопа нет) — считаем один монитор, чтобы не обнулять расчёт.
#[cfg(windows)]
pub fn count() -> u32 {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CMONITORS};
    let n = unsafe { GetSystemMetrics(SM_CMONITORS) };
    if n > 0 {
        n as u32
    } else {
        1
    }
}

/// Не-Windows: один монитор (dev-сборки, тесты).
#[cfg(not(windows))]
pub fn count() -> u32 {
    1
}