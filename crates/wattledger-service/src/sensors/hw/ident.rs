//! Сборка IdentificationLayer HAL (v1.7): SMBIOS → CPUID → PCI → драйверы.
//!
//! Вызывается из probe_all один раз за probe, заполняет HwInventory.ident.
//! Порядок важен: machine_id сначала из SMBIOS (Type 1 UUID), при его
//! отсутствии — из реестра (MachineGuid). PCI-энумерация заодно подшивает
//! пропавшие pci_id видеоадаптеров (на части машин WMI их не отдаёт).
//!
//! Всё только чтение, без админ-прав и без драйверов; любой источник
//! может вернуть пусто — инвентарь не ломается.

use wattledger_core::model::{GpuInventory, HwInventory, IdentInfo, PciDevice};

use super::{cpuid, driver, pci, smbios};

/// Vendor ID PCI по вендору GPU — для подшивки pci_id.
fn ven_for(vendor: &str) -> &'static str {
    match vendor {
        "nvidia" => "10DE",
        "amd" => "1002",
        "intel" => "8086",
        _ => "",
    }
}

/// Подшивает пустые pci_id видеоадаптеров из PCI-устройств класса Display.
/// Существующие значения не трогает. Чистая функция — тестируется без железа.
pub fn fill_gpu_pci_ids(gpus: &mut [GpuInventory], devices: &[PciDevice]) {
    for g in gpus.iter_mut() {
        if !g.pci_id.is_empty() {
            continue;
        }
        let ven = ven_for(&g.vendor);
        if ven.is_empty() {
            continue;
        }
        if let Some(d) = devices
            .iter()
            .find(|d| d.class == "Display" && d.vendor_id == ven)
        {
            g.pci_id = format!("VEN_{}&DEV_{}", d.vendor_id, d.device_id);
        }
    }
}

/// MachineGuid из реестра (HKLM\SOFTWARE\Microsoft\Cryptography) —
/// fallback machine_id, когда SMBIOS недоступен. Пустая строка — не найден.
fn registry_machine_guid() -> String {
    use windows::core::w;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::Win32::Foundation::ERROR_SUCCESS;
    unsafe {
        let mut key = HKEY(std::ptr::null_mut());
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Cryptography"),
            0,
            KEY_READ,
            &mut key,
        ) != ERROR_SUCCESS
        {
            return String::new();
        }
        let mut buf = [0u16; 64];
        let mut len = (buf.len() * 2) as u32;
        let rc = RegQueryValueExW(
            key,
            w!("MachineGuid"),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut len),
        );
        let _ = RegCloseKey(key);
        if rc != ERROR_SUCCESS {
            return String::new();
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end]).trim().to_string()
    }
}

/// Заполняет inv.ident: SMBIOS/CPUID/PCI/драйверы + подшивка pci_id GPU.
pub fn collect(inv: &mut HwInventory) {
    let mut ident = IdentInfo::default();

    // 1. SMBIOS: UUID машины (Type 1) — авторитетный machine_id.
    if let Some(data) = smbios::collect() {
        ident.smbios = true;
        ident.machine_id = data.machine_uuid;
    }
    if ident.machine_id.is_empty() {
        ident.machine_id = registry_machine_guid();
    }

    // 2. CPUID: family/model/stepping/ядра/AES/AVX2.
    cpuid::fill_ident(&mut ident);

    // 3. PCI-энумерация: список устройств + подшивка pci_id GPU.
    let (devices, ok) = pci::enumerate();
    ident.pci = ok;
    fill_gpu_pci_ids(&mut inv.gpus, &devices);
    ident.pci_devices = devices;

    // 4. Слой драйверов: PawnIO/WinRing0/HVCI (только чтение).
    let drv = driver::check();
    ident.driver = drv.summary();
    ident.hvci = drv.hvci;

    inv.ident = ident;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpu(vendor: &str, pci_id: &str) -> GpuInventory {
        GpuInventory {
            vendor: vendor.to_string(),
            pci_id: pci_id.to_string(),
            ..Default::default()
        }
    }

    fn display(ven: &str, dev: &str) -> PciDevice {
        PciDevice {
            class: "Display".into(),
            vendor_id: ven.into(),
            device_id: dev.into(),
            name: String::new(),
        }
    }

    #[test]
    fn fills_missing_pci_id_by_vendor() {
        let devices = vec![display("1002", "73BF"), display("8086", "46A6")];
        let mut gpus = vec![
            gpu("amd", ""),            // подшьётся 1002
            gpu("intel", "VEN_8086"),  // уже заполнен — не трогаем
            gpu("other", ""),          // нет вендора — пусто
        ];
        fill_gpu_pci_ids(&mut gpus, &devices);
        assert_eq!(gpus[0].pci_id, "VEN_1002&DEV_73BF");
        assert_eq!(gpus[1].pci_id, "VEN_8086");
        assert_eq!(gpus[2].pci_id, "");
    }

    #[test]
    fn no_devices_no_change() {
        let mut gpus = vec![gpu("nvidia", "")];
        fill_gpu_pci_ids(&mut gpus, &[]);
        assert_eq!(gpus[0].pci_id, "");
    }
}