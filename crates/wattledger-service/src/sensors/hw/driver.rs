//! Слой низкоуровневых драйверов (IdentificationLayer HAL, v1.7).
//!
//! Проверяет БЕЗ изменений системы, только чтение:
//!  - установлены ли драйверы, через которые Argus/LHM читают мощность CPU/GPU
//!    (PawnIO, WinRing0) — служба существует и запущена;
//!  - включён ли HVCI/VBS (блокировка неподписанных драйверов ядра) —
//!    из реестра DeviceGuard\Scenarios.
//!
//! Ни один драйвер не устанавливается и не запускается: если его нет —
//! модель мощности остаётся на PDH-оценках, и это честно видно в UI.

/// Состояние слоя драйверов на момент probe.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DriverLayer {
    /// Служба PawnIO существует и запущена.
    pub pawnio: bool,
    /// Служба WinRing0 существует и запущена.
    pub winring0: bool,
    /// HVCI (Memory Integrity) включён — неподписанные драйверы не загрузятся.
    pub hvci: bool,
}

impl DriverLayer {
    /// Есть ли вообще низкоуровневый доступ к железу (для логов/UI).
    pub fn any_driver(&self) -> bool {
        self.pawnio || self.winring0
    }

    /// Короткая сводка для IdentInfo.driver: "PawnIO: нет, WinRing0: да, HVCI: вкл".
    pub fn summary(&self) -> String {
        let yes_no = |b: bool| if b { "да" } else { "нет" };
        format!(
            "PawnIO: {}, WinRing0: {}, HVCI: {}",
            yes_no(self.pawnio),
            yes_no(self.winring0),
            if self.hvci { "вкл" } else { "выкл" }
        )
    }
}

/// Служба существует (в SCM) и находится в состоянии RUNNING.
/// Только чтение: SC_MANAGER_CONNECT + SERVICE_QUERY_STATUS — прав не требует.
fn service_running(name: &str) -> bool {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::System::Services::{
        CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatusEx,
        SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO, SERVICE_QUERY_STATUS, SERVICE_RUNNING,
        SERVICE_STATUS,
    };
    // Имя службы приходит в рантайме: w! принимает только литералы,
    // поэтому собираем HSTRING из &str (Param<PCWSTR> реализован для &HSTRING).
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let name_w = match HSTRING::from_wide(&wide) {
        Ok(h) => h,
        Err(_) => return false,
    };
    unsafe {
        // PCWSTR::null() — локальный SCM; доступ только на чтение состояния.
        let mgr = match OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) {
            Ok(m) => m,
            Err(_) => return false,
        };
        let running = OpenServiceW(mgr, &name_w, SERVICE_QUERY_STATUS)
            .and_then(|svc| {
                let mut status: SERVICE_STATUS = std::mem::zeroed();
                let mut needed = 0u32;
                let r = QueryServiceStatusEx(
                    svc,
                    SC_STATUS_PROCESS_INFO,
                    Some(as_bytes(&mut status)),
                    &mut needed,
                );
                let _ = CloseServiceHandle(svc);
                Ok(r.is_ok() && status.dwCurrentState == SERVICE_RUNNING)
            })
            .unwrap_or(false);
        let _ = CloseServiceHandle(mgr);
        running
    }
}

/// Приводит &mut SERVICE_STATUS к буферным байтам для QueryServiceStatusEx.
unsafe fn as_bytes<T>(t: &mut T) -> &mut [u8] {
    std::slice::from_raw_parts_mut(t as *mut T as *mut u8, std::mem::size_of::<T>())
}

/// HVCI включён? Читаем DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity\Enabled.
/// Ключа нет (старая Windows / политика не задана) — считаем выключенным.
fn hvci_enabled() -> bool {
    use windows::core::w;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    // Функции реестра возвращают WIN32_ERROR (не Result), у HKEY нет Default.
    unsafe {
        let mut key = HKEY(std::ptr::null_mut());
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            w!(r"SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity"),
            0,
            KEY_READ,
            &mut key,
        ) != ERROR_SUCCESS
        {
            return false;
        }
        let mut val = 0u32;
        let mut len = 4u32;
        let rc = RegQueryValueExW(
            key,
            w!("Enabled"),
            None,
            None,
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut len),
        );
        let _ = RegCloseKey(key);
        rc == ERROR_SUCCESS && val == 1
    }
}

/// Проверка слоя драйверов: только чтение, без прав администратора.
pub fn check() -> DriverLayer {
    let pawnio = service_running("PawnIO");
    let winring0 = service_running("WinRing0_1_2_0");
    let hvci = hvci_enabled();
    let layer = DriverLayer {
        pawnio,
        winring0,
        hvci,
    };
    tracing::debug!(
        "Драйверный слой: {} (доступ к MSR/PCI-конфигурации: {})",
        layer.summary(),
        if layer.any_driver() {
            "есть"
        } else {
            "нет"
        }
    );
    layer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_formats() {
        let d = DriverLayer::default();
        assert_eq!(d.summary(), "PawnIO: нет, WinRing0: нет, HVCI: выкл");
        assert!(!d.any_driver());
        let d = DriverLayer {
            pawnio: true,
            winring0: false,
            hvci: true,
        };
        assert_eq!(d.summary(), "PawnIO: да, WinRing0: нет, HVCI: вкл");
        assert!(d.any_driver());
    }

    /// Живая проверка (только чтение): `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn check_live() {
        let d = check();
        println!("Драйверы live: {}", d.summary());
    }
}