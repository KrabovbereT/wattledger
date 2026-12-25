//! PCI-энумерация через SetupAPI/Configuration Manager (IdentificationLayer
//! HAL, v1.7). Без админ-прав: DIGCF_PRESENT + DIGCF_ALLCLASSES работает
//! для любого пользователя.
//!
//! Нужна для авторитетных PCI ID (VEN/DEV) GPU/NVMe/NIC — они идут из
//! HardwareID устройства, а не из строк WMI, которые на части машин пустые.
//! Фильтр классов: Display (GPU), Net (NIC), SCSIAdapter (NVMe/RAID).

use windows::core::{GUID, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    SetupDiGetDeviceRegistryPropertyW, SP_DEVINFO_DATA, DIGCF_ALLCLASSES, DIGCF_PRESENT,
    SPDRP_CLASS, SPDRP_FRIENDLYNAME, SPDRP_HARDWAREID, SETUP_DI_REGISTRY_PROPERTY,
};
use windows::Win32::Foundation::HWND;

use wattledger_core::model::PciDevice;

/// Классы, интересные для модели мощности и идентификации.
const CLASSES: [&str; 3] = ["Display", "Net", "SCSIAdapter"];

/// Чистый разбор первой строки HardwareID вида `PCI\VEN_10DE&DEV_2206&…`
/// в (vendor_id, device_id) — hex без префиксов. None — не PCI-ID.
pub fn parse_pci_ids(hwid: &str) -> Option<(String, String)> {
    let up = hwid.to_uppercase();
    let v = up.find("VEN_")? + 4;
    let d = up.find("DEV_")? + 4;
    let ven = up.get(v..v + 4)?;
    let dev = up.get(d..d + 4)?;
    let hex = |s: &str| s.len() == 4 && s.chars().all(|c| c.is_ascii_hexdigit());
    if hex(ven) && hex(dev) {
        Some((ven.to_string(), dev.to_string()))
    } else {
        None
    }
}

/// Строковое свойство устройства (REG_SZ / первая строка REG_MULTI_SZ).
/// При ошибке или нехватке места — пустая строка (энумерация не роняется).
unsafe fn prop_string(
    hdev: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    di: &SP_DEVINFO_DATA,
    prop: SETUP_DI_REGISTRY_PROPERTY,
) -> String {
    let mut buf = [0u16; 1024];
    let bytes: &mut [u8] = std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, buf.len() * 2);
    if SetupDiGetDeviceRegistryPropertyW(hdev, di, prop, None, Some(bytes), None).is_err() {
        return String::new();
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Энумерация present-устройств всех классов; возвращает (список, ok).
/// ok=false — SetupDiGetClassDevsW не открылся (дефект ОС); список пуст.
pub fn enumerate() -> (Vec<PciDevice>, bool) {
    let mut out = Vec::new();
    let ok = unsafe {
        let hdev = match SetupDiGetClassDevsW(
            None,
            PCWSTR::null(),
            HWND(std::ptr::null_mut()),
            DIGCF_PRESENT | DIGCF_ALLCLASSES,
        ) {
            Ok(h) => h,
            Err(_) => return (out, false),
        };
        let mut idx = 0u32;
        loop {
            let mut di = SP_DEVINFO_DATA {
                cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
                ClassGuid: GUID::zeroed(),
                DevInst: 0,
                Reserved: 0,
            };
            if SetupDiEnumDeviceInfo(hdev, idx, &mut di).is_err() {
                break;
            }
            idx += 1;
            let class = prop_string(hdev, &di, SPDRP_CLASS);
            if !CLASSES.contains(&class.as_str()) {
                continue;
            }
            let hwid = prop_string(hdev, &di, SPDRP_HARDWAREID);
            let (vendor_id, device_id) = match parse_pci_ids(&hwid) {
                Some(v) => v,
                None => continue,
            };
            let name = prop_string(hdev, &di, SPDRP_FRIENDLYNAME);
            out.push(PciDevice {
                class,
                vendor_id,
                device_id,
                name,
            });
        }
        let _ = SetupDiDestroyDeviceInfoList(hdev);
        true
    };
    (out, ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ids_nvidia_amd_intel() {
        assert_eq!(
            parse_pci_ids(r"PCI\VEN_10DE&DEV_2206&SUBSYS_12345678&REV_A1"),
            Some(("10DE".into(), "2206".into()))
        );
        assert_eq!(
            parse_pci_ids("PCI\\VEN_1002&DEV_73BF"),
            Some(("1002".into(), "73BF".into()))
        );
        assert_eq!(
            parse_pci_ids(r"pci\ven_8086&dev_46d0"),
            Some(("8086".into(), "46D0".into()))
        );
    }

    #[test]
    fn parse_ids_garbage() {
        assert_eq!(parse_pci_ids(""), None);
        assert_eq!(parse_pci_ids("USB\\VID_1234&PID_5678"), None);
        assert_eq!(parse_pci_ids("PCI\\VEN_ZZZZ&DEV_2206"), None);
        assert_eq!(parse_pci_ids("PCI\\VEN_10DE"), None);
    }

    /// Живой дамп: запуск `cargo test -p wattledger-service pci -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn dump_pci_live() {
        let (devices, ok) = enumerate();
        println!("PCI live: ok={ok}, устройств={}", devices.len());
        for d in &devices {
            println!(
                "  [{}] VEN_{} DEV_{} — {}",
                d.class, d.vendor_id, d.device_id, d.name
            );
        }
        assert!(ok, "SetupAPI обязан открываться без админ-прав");
    }
}