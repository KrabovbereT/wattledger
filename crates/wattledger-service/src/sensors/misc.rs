//! Оценка RAM, дисков, NIC и Board/VRM/Fans. Все значения — модель (Estimate):
//! физических сенсоров мощности у этих компонентов нет, и это честно помечается в UI.
//!
//! v1.7: оценки типизированы по данным инвентаря (число планок RAM, тип
//! носителя диска, скорость линка NIC) вместо единых констант. Калибровка
//! сохранена: 2×16 ГБ DDR4 = 3 Вт, как и раньше.

use wattledger_core::model::{DiskInfo, NetInfo};
use wattledger_core::settings::Config;

/// Один модуль ОЗУ (любого типа): ~1.5 Вт. 2 планки = 3 Вт — прежнее значение.
pub const RAM_W_PER_MODULE: f64 = 1.5;
/// Fallback, если число планок неизвестно (старая константа 2×DDR4).
pub const RAM_AUTO_W: f64 = 3.0;
/// NIC (Intel I211 GbE): ~1.5 Вт типично.
pub const NIC_W: f64 = 1.5;
/// NIC 2.5GbE: ~2.5 Вт.
pub const NIC_W_2G5: f64 = 2.5;
/// NIC 10GbE: ~3 Вт.
pub const NIC_W_10G: f64 = 3.0;
/// NIC в ожидании (адаптер есть, линка нет): ~0.5 Вт.
pub const NIC_IDLE_W: f64 = 0.5;
/// Fallback-диск, если тип неизвестен (прежняя средняя оценка).
pub const DISK_W_PER_DRIVE: f64 = 4.0;
/// HDD 3.5": ~7 Вт в работе (spinup выше, но кратковременно).
pub const DISK_W_HDD: f64 = 7.0;
/// SATA SSD: ~2.5 Вт.
pub const DISK_W_SSD: f64 = 2.5;
/// NVMe SSD: ~5 Вт под нагрузкой.
pub const DISK_W_NVME: f64 = 5.0;

/// RAM: manual из настроек, иначе по числу планок; планок нет — старая константа.
pub fn ram_w(cfg: &Config, modules: usize) -> f64 {
    if cfg.ram_w_mode == "manual" {
        cfg.ram_w_manual
    } else if modules > 0 {
        modules as f64 * RAM_W_PER_MODULE
    } else {
        RAM_AUTO_W
    }
}

/// Число логических дисков через GetLogicalDrives (битовая маска A..Z).
pub fn disk_drive_count() -> u32 {
    let mask = unsafe { windows::Win32::Storage::FileSystem::GetLogicalDrives() };
    mask.count_ones()
}

/// Модельная мощность одного диска по типу носителя (DiskInfo.rotation).
pub fn disk_w_for(rotation: &str) -> f64 {
    match rotation {
        "hdd" => DISK_W_HDD,
        "ssd" => DISK_W_SSD,
        "nvme" => DISK_W_NVME,
        _ => DISK_W_PER_DRIVE,
    }
}

/// Диски: сумма по типам из инвентаря; инвентарь пуст — прежний fallback
/// через GetLogicalDrives × DISK_W_PER_DRIVE.
pub fn disks_w_typed(disks: &[DiskInfo]) -> f64 {
    if disks.is_empty() {
        return disk_drive_count().max(1) as f64 * DISK_W_PER_DRIVE;
    }
    disks.iter().map(|d| disk_w_for(&d.rotation)).sum()
}

/// NIC: физические адаптеры из инвентаря; powered по линку (10GbE > 2.5GbE > GbE),
/// без линка — idle. Физических адаптеров нет (VM) — прежняя константа.
pub fn nic_w(nets: &[NetInfo]) -> f64 {
    let mut physical = 0;
    let mut sum = 0.0;
    for n in nets {
        if !n.physical {
            continue;
        }
        physical += 1;
        sum += if n.connected {
            if n.speed_mbps >= 10_000 {
                NIC_W_10G
            } else if n.speed_mbps >= 2_500 {
                NIC_W_2G5
            } else {
                NIC_W
            }
        } else {
            NIC_IDLE_W
        };
    }
    if physical == 0 {
        NIC_W
    } else {
        sum.max(NIC_IDLE_W)
    }
}

pub fn board_w(cfg: &Config) -> f64 {
    cfg.board_vrm_fans_w
}

/// Реальная загрузка ОЗУ через GlobalMemoryStatusEx: (всего ГБ, занято ГБ, %).
/// Это измерение, а не модель — совпадает с тем, что показывает Argus/Диспетчер задач.
pub fn ram_usage() -> (f64, f64, f64) {
    #[cfg(windows)]
    {
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() {
            let gb = 1024.0 * 1024.0 * 1024.0;
            let total = m.ullTotalPhys as f64 / gb;
            let used = (m.ullTotalPhys - m.ullAvailPhys) as f64 / gb;
            return (total, used, m.dwMemoryLoad as f64);
        }
        (0.0, 0.0, 0.0)
    }
    #[cfg(not(windows))]
    {
        (0.0, 0.0, 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_w_for_types() {
        assert_eq!(disk_w_for("hdd"), 7.0);
        assert_eq!(disk_w_for("ssd"), 2.5);
        assert_eq!(disk_w_for("nvme"), 5.0);
        assert_eq!(disk_w_for("unknown"), 4.0);
        assert_eq!(disk_w_for(""), 4.0);
    }

    #[test]
    fn disks_w_typed_sums_and_fallback() {
        let disks = vec![
            DiskInfo { rotation: "nvme".into(), ..Default::default() },
            DiskInfo { rotation: "hdd".into(), ..Default::default() },
        ];
        assert_eq!(disks_w_typed(&disks), 12.0);
        // Пустой инвентарь → fallback через GetLogicalDrives (≥ 1 диск × 4 Вт).
        assert!(disks_w_typed(&[]) >= 4.0);
    }

    #[test]
    fn nic_w_by_link_speed() {
        let net = |connected: bool, speed: u64, physical: bool| NetInfo {
            connected,
            speed_mbps: speed,
            physical,
            ..Default::default()
        };
        assert_eq!(nic_w(&[net(true, 10_000, true)]), 3.0);
        assert_eq!(nic_w(&[net(true, 2_500, true)]), 2.5);
        assert_eq!(nic_w(&[net(true, 1_000, true)]), 1.5);
        assert_eq!(nic_w(&[net(false, 0, true)]), 0.5);
        // Виртуальные адаптеры игнорируются.
        assert_eq!(nic_w(&[net(true, 1_000, false)]), 1.5);
        // Нет физических — прежняя константа.
        assert_eq!(nic_w(&[]), 1.5);
    }

    #[test]
    fn ram_w_manual_and_per_module() {
        let cfg = Config::default();
        // Auto: 2 планки = 3 Вт (калибровка сохранена), 4 планки = 6 Вт.
        assert_eq!(ram_w(&cfg, 2), 3.0);
        assert_eq!(ram_w(&cfg, 4), 6.0);
        // Планок нет — старая константа.
        assert_eq!(ram_w(&cfg, 0), RAM_AUTO_W);
    }
}