use crate::model::dc_parts;

/// Коэффициент полезного действия блока питания задаётся в процентах
/// (80+ White/Bronze/Silver/Gold/Platinum/Titanium), по умолчанию 90%.
pub const DEFAULT_PSU_EFFICIENCY: f64 = 90.0;

/// DC = CPU Package + GPU Board + RAM + Disks + NIC + Board/VRM/Fans
pub fn dc_watts(cpu_w: f64, gpu_w: f64, ram_w: f64, disks_w: f64, nic_w: f64, board_w: f64) -> f64 {
    dc_parts(cpu_w, gpu_w, ram_w, disks_w, nic_w, board_w)
}

/// Нормализация КПД: принимаем и проценты (90 → 0.90), и доли (0.90).
/// КПД <= 0 трактуем как 100% (защита от деления на ноль);
/// вне разумного диапазона 50..99% — безопасное значение 0.90.
pub fn norm_eff(e: f64) -> f64 {
    if e <= 0.0 {
        return 1.0;
    }
    let v = if e > 1.0 { e / 100.0 } else { e };
    if v > 0.5 && v <= 0.99 { v } else { 0.90 }
}

/// AC = DC / PSU_Efficiency + External_Monitor_Peripherals
///
/// `psu_eff` — процент (90.0) или доля (0.90); нормализуется через `norm_eff`.
pub fn ac_watts(dc_w: f64, psu_eff: f64, ext_w: f64) -> f64 {
    dc_w / norm_eff(psu_eff) + ext_w
}

/// kWh += AC_W * dt_sec / 3_600_000
pub fn kwh_delta(ac_w: f64, dt_sec: f64) -> f64 {
    ac_w * dt_sec / 3_600_000.0
}

/// Стоимость: cost = kWh * tariff_rub_per_kwh
pub fn cost_rub(kwh: f64, tariff_rub_per_kwh: f64) -> f64 {
    kwh * tariff_rub_per_kwh
}

/// Стоимость текущей нагрузки в ₽/ч: (AC_W / 1000) * тариф.
pub fn price_per_hour_w(ac_w: f64, tariff_rub_per_kwh: f64) -> f64 {
    ac_w / 1000.0 * tariff_rub_per_kwh
}

/// Округление до `digits` знаков после запятой для отображения.
pub fn round(v: f64, digits: u32) -> f64 {
    let m = 10f64.powi(digits as i32);
    (v * m).round() / m
}
