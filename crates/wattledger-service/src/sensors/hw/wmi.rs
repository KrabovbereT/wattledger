//! Инвентарь оборудования через WMI (Win32_* классы + WmiMonitorID + SMART).
//!
//! Все запросы — read-only. Ошибка одного класса не роняет остальные:
//! возвращаем частичный инвентарь + причину ошибки первого критичного класса.
//! WARN-троттлинг делает вызывающая сторона (раз в hw_probe_interval_s).

use std::collections::HashMap;

use wmi::{Variant, WMIConnection};
use wattledger_core::model::{
    BiosInfo, BoardInfo, BatteryInfo, CpuInventory, DiskInfo, GpuInventory, HwInventory,
    MonitorInfo, NetInfo, RamModule, SystemInfo,
};

use super::{cpu_vendor_from_cpuid, gpu_vendor_from_pnp};

type Row = HashMap<String, Variant>;

fn vstr(row: &Row, key: &str) -> String {
    match row.get(key) {
        Some(Variant::String(s)) => s.clone(),
        _ => String::new(),
    }
}

fn vi64(row: &Row, key: &str) -> i64 {
    match row.get(key) {
        Some(Variant::I1(v)) => *v as i64,
        Some(Variant::I2(v)) => *v as i64,
        Some(Variant::I4(v)) => *v as i64,
        Some(Variant::I8(v)) => *v as i64,
        Some(Variant::UI1(v)) => *v as i64,
        Some(Variant::UI2(v)) => *v as i64,
        Some(Variant::UI4(v)) => *v as i64,
        Some(Variant::UI8(v)) => *v as i64,
        Some(Variant::Bool(b)) => *b as i64,
        _ => 0,
    }
}

fn vbool(row: &Row, key: &str) -> bool {
    match row.get(key) {
        Some(Variant::Bool(b)) => *b,
        _ => false,
    }
}

/// SafeArray u16 (WmiMonitorID) → ASCII-строка без NUL.
fn u16_arr_to_str(v: Option<&Variant>) -> String {
    match v {
        Some(Variant::Array(items)) => items
            .iter()
            .filter_map(|it| match it {
                Variant::UI2(x) => char::from_u32(*x as u32),
                Variant::I2(x) if *x >= 0 => char::from_u32(*x as u32),
                _ => None,
            })
            .filter(|c| *c != '\0')
            .collect(),
        _ => String::new(),
    }
}

fn query(con: &WMIConnection, sql: &str) -> Result<Vec<Row>, String> {
    // raw_query<T> возвращает Vec<T> по строке запроса (T = тип строки).
    con.raw_query::<Row>(sql)
        .map_err(|e| format!("{sql}: {e}"))
}

/// PCI ID вида "VEN_10DE&DEV_2206" из PNPDeviceID: берём VEN_ вместе
/// с полем DEV_ (до следующего '&'), как в стандартном представлении.
fn pci_id_from_pnp(pnp: &str) -> String {
    let up = pnp.to_uppercase();
    let start = match up.find("VEN_") {
        Some(s) => s,
        None => return String::new(),
    };
    let dev = match up[start..].find("DEV_") {
        Some(p) => start + p,
        None => return up[start..].to_string(),
    };
    let end = up[dev..].find('&').map(|p| dev + p).unwrap_or(up.len());
    up[start..end].to_string()
}

/// Тип диска для модели потребления: "hdd" | "ssd" | "nvme" | "unknown".
/// Приоритет: MSFT_PhysicalDisk (DeviceId = номер диска строкой; BusType 17 =
/// NVMe, MediaType 3=HDD, 4/5=SSD); Win32_DiskDrive.MediaType HDD и SSD не
/// различает, поэтому запасная эвристика — по названию (NVMe-накопители
/// почти всегда содержат "NVMe").
fn rotation_for(map: &HashMap<String, (i64, i64)>, device_id: &str, model: &str) -> String {
    // "\\.\PHYSICALDRIVE4" → "4" (ключ MSFT_PhysicalDisk.DeviceId).
    let num: String = device_id
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    if let Some((media, bus)) = map.get(&num) {
        if *bus == 17 {
            return "nvme".to_string();
        }
        match *media {
            3 => return "hdd".to_string(),
            4 | 5 => return "ssd".to_string(),
            _ => {}
        }
    }
    if model.to_uppercase().contains("NVME") {
        "nvme".to_string()
    } else {
        "unknown".to_string()
    }
}

/// Полный инвентарь. Второй элемент Err — причина, если WMI недоступен вовсе.
pub fn collect_inventory() -> (HwInventory, Option<String>) {
    let con = match WMIConnection::new() {
        Ok(c) => c,
        Err(e) => return (HwInventory::default(), Some(format!("WMI: {e}"))),
    };
    let mut inv = HwInventory::default();
    let mut first_err: Option<String> = None;
    let mut note = |e: String| {
        if first_err.is_none() {
            first_err = Some(e);
        }
    };

    // CPU.
    match query(&con, "SELECT * FROM Win32_Processor") {
        Ok(rows) => {
            if let Some(r) = rows.first() {
                inv.cpu = CpuInventory {
                    name: vstr(r, "Name").trim().to_string(),
                    vendor: cpu_vendor_from_cpuid(),
                    max_mhz: vi64(r, "MaxClockSpeed") as u32,
                    cores: vi64(r, "NumberOfCores") as u32,
                };
            }
        }
        Err(e) => note(e),
    }

    // GPU: дедуп по PCI ID.
    match query(&con, "SELECT * FROM Win32_VideoController") {
        Ok(rows) => {
            let mut seen: Vec<String> = Vec::new();
            for (i, r) in rows.iter().enumerate() {
                let pnp = vstr(r, "PNPDeviceID");
                let pci = pci_id_from_pnp(&pnp);
                if !pci.is_empty() && seen.contains(&pci) {
                    continue;
                }
                if !pci.is_empty() {
                    seen.push(pci.clone());
                }
                let raw_ram = vi64(r, "AdapterRAM");
                inv.gpus.push(GpuInventory {
                    index: i as u32,
                    name: vstr(r, "Name").trim().to_string(),
                    vendor: gpu_vendor_from_pnp(&pnp),
                    pci_id: pci,
                    adapter_ram_gb: if raw_ram > 0 {
                        raw_ram as f64 / (1024.0 * 1024.0 * 1024.0)
                    } else {
                        0.0
                    },
                    driver_version: vstr(r, "DriverVersion"),
                });
            }
        }
        Err(e) => note(e),
    }

    // RAM: планки. SMBIOSMemoryType — тот же код, что и байт Memory Type
    // из SMBIOS Type 17 (легаси-свойство MemoryType — другая таблица кодов).
    match query(&con, "SELECT * FROM Win32_PhysicalMemory") {
        Ok(rows) => {
            for r in &rows {
                inv.ram_modules.push(RamModule {
                    slot: vstr(r, "DeviceLocator"),
                    manufacturer: vstr(r, "Manufacturer").trim().to_string(),
                    part_number: vstr(r, "PartNumber").trim().to_string(),
                    capacity_gb: vi64(r, "Capacity") as f64 / (1024.0 * 1024.0 * 1024.0),
                    speed_mhz: vi64(r, "Speed") as u32,
                    memory_type: super::smbios::mem_type_name(vi64(r, "SMBIOSMemoryType") as u8).to_string(),
                });
            }
        }
        Err(e) => note(e),
    }

    // Диски + SMART (опционально: класс может отсутствовать).
    let smart = match query(&con, "SELECT * FROM MSStorageDriver_ATAPISmartData") {
        Ok(rows) if !rows.is_empty() => "available".to_string(),
        _ => "none".to_string(),
    };
    // MediaType/BusType дисков: класс MSFT_PhysicalDisk лежит в отдельном
    // namespace; на старых системах его нет — тогда rotation остаётся "unknown".
    let mut disk_types: HashMap<String, (i64, i64)> = HashMap::new();
    if let Ok(pcon) = WMIConnection::with_namespace_path("root\\microsoft\\windows\\storage") {
        if let Ok(rows) = pcon.raw_query::<Row>("SELECT DeviceId, MediaType, BusType FROM MSFT_PhysicalDisk") {
            for r in &rows {
                disk_types.insert(
                    vstr(r, "DeviceId"),
                    (vi64(r, "MediaType"), vi64(r, "BusType")),
                );
            }
        }
    }
    match query(&con, "SELECT * FROM Win32_DiskDrive") {
        Ok(rows) => {
            for r in &rows {
                let device_id = vstr(r, "DeviceID");
                let model = vstr(r, "Model").trim().to_string();
                // "\\.\PHYSICALDRIVE4" → 4 (для сопоставления с PDH PhysicalDisk("4 C:")).
                // rsplit_once ищет ПОСЛЕДНИЙ символ по предикату и отдаёт всё ПОСЛЕ
                // него, поэтому предикат — «не цифра»: отрезаем ведущую часть.
                let number = device_id
                    .rsplit_once(|c: char| !c.is_ascii_digit())
                    .map(|(_, d)| d.parse::<u32>().unwrap_or(0))
                    .unwrap_or(0);
                inv.disks.push(DiskInfo {
                    number,
                    rotation: rotation_for(&disk_types, &device_id, &model),
                    model,
                    interface: vstr(r, "InterfaceType"),
                    media_type: vstr(r, "MediaType"),
                    size_gb: vi64(r, "Size") as f64 / (1024.0 * 1024.0 * 1024.0),
                    smart: smart.clone(),
                });
            }
        }
        Err(e) => note(e),
    }

    // Сеть.
    match query(&con, "SELECT * FROM Win32_NetworkAdapter") {
        Ok(rows) => {
            for r in &rows {
                let phys = vbool(r, "PhysicalAdapter");
                let enabled = vbool(r, "NetEnabled");
                let status = vi64(r, "NetConnectionStatus");
                let name = if vstr(r, "NetConnectionID").is_empty() {
                    vstr(r, "Name")
                } else {
                    vstr(r, "NetConnectionID")
                };
                // Виртуальные/скрытые не показываем, если есть физические.
                inv.nets.push(NetInfo {
                    name: name.trim().to_string(),
                    driver_name: vstr(r, "Name").trim().to_string(),
                    mac: vstr(r, "MACAddress"),
                    speed_mbps: vi64(r, "Speed").max(0) as u64,
                    connected: status == 2 || enabled,
                    physical: phys,
                });
            }
        }
        Err(e) => note(e),
    }

    // Плата / BIOS / система.
    match query(&con, "SELECT * FROM Win32_BaseBoard") {
        Ok(rows) => {
            if let Some(r) = rows.first() {
                inv.board = BoardInfo {
                    manufacturer: vstr(r, "Manufacturer").trim().to_string(),
                    product: vstr(r, "Product").trim().to_string(),
                    version: vstr(r, "Version").trim().to_string(),
                };
            }
        }
        Err(e) => note(e),
    }
    match query(&con, "SELECT * FROM Win32_BIOS") {
        Ok(rows) => {
            if let Some(r) = rows.first() {
                inv.bios = BiosInfo {
                    manufacturer: vstr(r, "Manufacturer").trim().to_string(),
                    version: vstr(r, "SMBIOSBIOSVersion").trim().to_string(),
                    release_date: vstr(r, "ReleaseDate"),
                };
            }
        }
        Err(e) => note(e),
    }
    match query(&con, "SELECT * FROM Win32_ComputerSystem") {
        Ok(rows) => {
            if let Some(r) = rows.first() {
                inv.system = SystemInfo {
                    manufacturer: vstr(r, "Manufacturer").trim().to_string(),
                    model: vstr(r, "Model").trim().to_string(),
                    pc_system_type: vi64(r, "PCSystemType") as u32,
                };
            }
        }
        Err(e) => note(e),
    }

    // Батарея (на десктопе классов нет — present=false, это нормально).
    match query(&con, "SELECT * FROM Win32_Battery") {
        Ok(rows) => {
            if let Some(r) = rows.first() {
                let status = vi64(r, "BatteryStatus") as u32;
                inv.battery = BatteryInfo {
                    present: true,
                    charge_pct: vi64(r, "EstimatedChargeRemaining") as u32,
                    on_ac: status & 2 != 0,
                    status_code: status,
                };
            }
        }
        // Ошибки тут не считаем критичными: на десктопе класса может не быть.
        Err(_) => {}
    }

    (inv, first_err)
}

/// Мониторы из ROOT\\WMI\\WmiMonitorID (производитель/модель/год).
/// Пустой список — не ошибка (служба в Session 0, RDP и т.п.).
pub fn collect_monitor_ids() -> Vec<MonitorInfo> {
    let con = match WMIConnection::with_namespace_path("ROOT\\WMI") {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let rows = match con.raw_query::<Row>("SELECT * FROM WmiMonitorID") {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };
    rows.iter()
        .map(|r| MonitorInfo {
            manufacturer: u16_arr_to_str(r.get("ManufacturerName")),
            model: u16_arr_to_str(r.get("ProductNameID")),
            name: vstr(r, "InstanceName"),
            year: vi64(r, "YearOfManufacture") as u32,
            dpi: 0,
            active: false,
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Тесты (без WMI: чистые хелперы).
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pci_id_extraction() {
        assert_eq!(
            pci_id_from_pnp(r"PCI\VEN_10DE&DEV_2206&SUBSYS_84141043&REV_A1"),
            "VEN_10DE&DEV_2206"
        );
        assert_eq!(pci_id_from_pnp("PCI\\VEN_1002&DEV_73BF"), "VEN_1002&DEV_73BF");
        assert_eq!(pci_id_from_pnp(""), "");
        assert_eq!(pci_id_from_pnp("ROOT\\BASIC"), "");
    }

    #[test]
    fn variant_str_and_int() {
        let mut row = Row::new();
        row.insert("Name".into(), Variant::from("AMD Ryzen"));
        row.insert("Speed".into(), Variant::from(3600u16));
        row.insert("Enabled".into(), Variant::from(true));
        assert_eq!(vstr(&row, "Name"), "AMD Ryzen");
        assert_eq!(vstr(&row, "Missing"), "");
        assert_eq!(vi64(&row, "Speed"), 3600);
        assert_eq!(vi64(&row, "Missing"), 0);
        assert!(vbool(&row, "Enabled"));
        assert!(!vbool(&row, "Missing"));
    }

    #[test]
    fn safe_array_u16_decode() {
        // SafeArray u16 приходит как Variant::Array(Vec<Variant::UI2>).
        let arr = Variant::Array(vec![
            Variant::from(b'A' as u16),
            Variant::from(b'B' as u16),
            Variant::from(0u16),
        ]);
        assert_eq!(u16_arr_to_str(Some(&arr)), "AB");
        assert_eq!(u16_arr_to_str(None), "");
    }
}