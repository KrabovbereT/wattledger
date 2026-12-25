//! Реестр источников телеметрии и инвентаря оборудования (v1.6).
//!
//! Ключевой принцип: вендор CPU/GPU определяется ДО загрузки каких-либо
//! вендорных DLL. На машине без адаптера AMD `atiadlxx.dll` не пробуется вовсе
//! (в логе — INFO «no AMD adapter», а не WARN), на машине без NVIDIA `nvml.dll`
//! не пробуется. Каждый источник отвечает на probe одним из исходов:
//! Ok / Unavailable(причина) / NeedsAdmin / Skipped(причина).
//!
//! Реестр на старте пишет ОДНУ INFO-строку probe-сводки и пере-proбится
//! не чаще, чем раз в `hw_probe_interval_s` секунд.

pub mod wmi;
/// SMBIOS-идентификация (IdentificationLayer HAL): RSMB без админ-прав.
pub mod smbios;
/// CPUID-идентификация (IdentificationLayer HAL): family/model/ядра.
pub mod cpuid;
/// PCI-энумерация через SetupAPI (IdentificationLayer HAL).
pub mod pci;
/// Слой драйверов: PawnIO/WinRing0/HVCI (только чтение).
pub mod driver;
/// Сборка HAL: SMBIOS+CPUID+PCI+драйверы → HwInventory.ident.
pub mod ident;

use std::time::{Duration, Instant};

use wattledger_core::model::{HwInventory, MonitorInfo, SourceStatus};
use wattledger_core::settings::Config;

/// Исход probe одного источника.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probe {
    /// Источник работает, данные доступны.
    Ok,
    /// Источник неприменим/сломан; причина — для лога и UI.
    Unavailable(String),
    /// Нужны права администратора; источник пропускается без ошибки.
    /// В v1.6 ни один источник не требует elevации — вариант остаётся
    /// частью контракта Probe для будущих источников.
    #[allow(dead_code)]
    NeedsAdmin,
    /// Источник сознательно пропущен (выключен в настройках, не реализован);
    /// причина — для лога и UI.
    Skipped(String),
}

impl Probe {
    pub fn status(&self) -> &'static str {
        match self {
            Probe::Ok => "ok",
            Probe::Unavailable(_) => "unavailable",
            Probe::NeedsAdmin => "needs_admin",
            Probe::Skipped(_) => "skipped",
        }
    }
    pub fn reason(&self) -> String {
        match self {
            Probe::Ok => String::new(),
            Probe::Unavailable(s) | Probe::Skipped(s) => s.clone(),
            Probe::NeedsAdmin => "нужны права администратора".to_string(),
        }
    }
}

/// Trait источника: id для лога/JSON, имя для UI, приоритет и probe.
pub trait SensorSource {
    fn id(&self) -> &'static str;
    fn label_ru(&self) -> &'static str;
    fn priority(&self) -> u32;
    fn probe(&self) -> Probe;
}

/// Реестр: статусы всех источников + probe-сводка одним INFO-сообщением.
#[derive(Debug, Default)]
pub struct SourceRegistry {
    pub sources: Vec<SourceStatus>,
    last_probe: Option<Instant>,
}

impl SourceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Начало нового probe: старые статусы сбрасываются, иначе список
    /// растёт с каждым re-probe (сводка дублировалась, инвентарь UI — тоже).
    pub fn begin(&mut self) {
        self.sources.clear();
    }

    pub fn record(&mut self, s: SourceStatus) {
        self.sources.push(s);
    }

    /// Строка сводки для лога: "nvml=skipped(нет адаптера NVIDIA), adl=ok, …".
    pub fn probe_line(&self) -> String {
        self.sources
            .iter()
            .map(|s| {
                if s.reason.is_empty() {
                    format!("{}={}", s.id, s.status)
                } else {
                    format!("{}={}({})", s.id, s.status, s.reason)
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Пишет ОДНУ INFO-строку со сводкой probe (вызывать один раз после probe_all).
    pub fn log_summary(&self) {
        tracing::info!("HW probe: {}", self.probe_line());
    }

    /// Пора ли пере-proбиться (раз в hw_probe_interval_s; первый probe — сразу).
    pub fn due(&self, cfg: &Config, force: bool) -> bool {
        if force {
            return true;
        }
        match self.last_probe {
            None => true,
            Some(t) => t.elapsed() >= Duration::from_secs(cfg.hw_probe_interval_s.max(30)),
        }
    }

    pub fn mark_probed(&mut self) {
        self.last_probe = Some(Instant::now());
    }
}

// ---------------------------------------------------------------------------
// Определение вендора ДО загрузки вендорных DLL.
// ---------------------------------------------------------------------------

/// Вендор CPU по CPUID (leaf 0). На не-x86 — "unknown".
pub fn cpu_vendor_from_cpuid() -> String {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::__cpuid;
        // __cpuid в актуальном std — safe-обёртка над интринсиком.
        let leaf = __cpuid(0);
        if leaf.eax < 1 {
            return "unknown".to_string();
        }
        let mut bytes = [0u8; 12];
        bytes[0..4].copy_from_slice(&leaf.ebx.to_le_bytes());
        bytes[4..8].copy_from_slice(&leaf.ecx.to_le_bytes());
        bytes[8..12].copy_from_slice(&leaf.edx.to_le_bytes());
        cpu_vendor_from_signature(&bytes)
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        "unknown".to_string()
    }
}

/// Разбор подписи CPUID по байтам: GenuineIntel / AuthenticAMD.
pub fn cpu_vendor_from_signature(bytes: &[u8]) -> String {
    let s = String::from_utf8_lossy(bytes);
    if s.contains("GenuineIntel") {
        "intel".to_string()
    } else if s.contains("AuthenticAMD") {
        "amd".to_string()
    } else {
        "other".to_string()
    }
}

/// Вендор GPU по PNPDeviceID вида `PCI\VEN_10DE&DEV_2206&…`.
pub fn gpu_vendor_from_pnp(pnp: &str) -> String {
    let up = pnp.to_uppercase();
    if up.contains("VEN_10DE") {
        "nvidia".to_string()
    } else if up.contains("VEN_1002") {
        "amd".to_string()
    } else if up.contains("VEN_8086") {
        "intel".to_string()
    } else {
        "other".to_string()
    }
}

pub fn vendor_label_ru(vendor: &str) -> &'static str {
    match vendor {
        "nvidia" => "NVIDIA",
        "amd" => "AMD",
        "intel" => "Intel",
        "other" => "другой",
        _ => "неизвестен",
    }
}

// ---------------------------------------------------------------------------
// Мониторы: EnumDisplayMonitors + GetMonitorInfoW + DPI + WmiMonitorID.
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod gdi_shim {
    use windows::Win32::Graphics::Gdi::{HMONITOR, MONITORINFO};
    use windows::Win32::UI::HiDpi::GetDpiForMonitor;

    /// GetMonitorInfoW → bool.
    pub unsafe fn monitor_info(h: HMONITOR, info: *mut MONITORINFO) -> bool {
        use windows::Win32::Graphics::Gdi::GetMonitorInfoW;
        unsafe { GetMonitorInfoW(h, info).as_bool() }
    }

    /// GetDpiForMonitor → (dpi_x, dpi_y); при ошибке — (0, 0).
    pub unsafe fn dpi(h: HMONITOR, t: windows::Win32::UI::HiDpi::MONITOR_DPI_TYPE) -> (u32, u32) {
        let mut x = 0u32;
        let mut y = 0u32;
        match unsafe { GetDpiForMonitor(h, t, &mut x, &mut y) } {
            Ok(()) => (x, y),
            Err(_) => (0, 0),
        }
    }
}

/// Активные мониторы и их эффективный DPI (в порядке EnumDisplayMonitors).
/// В Session 0 (служба) может вернуть пустой список — это не ошибка.
#[cfg(windows)]
pub fn enum_displays() -> Vec<(u32, bool)> {
    use windows::Win32::Foundation::{BOOL, LPARAM, TRUE};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HMONITOR, HDC, MONITORINFO};
    use windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI;

    thread_local! {
        static MONITORS: std::cell::RefCell<Vec<HMONITOR>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    // Псевдоним для типа RECT в сигнатуре callback (0.58: *mut RECT).
    #[allow(non_camel_case_types)]
    type RECT_ = windows::Win32::Foundation::RECT;

    unsafe extern "system" fn cb(hmon: HMONITOR, _dc: HDC, _rect: *mut RECT_, _data: LPARAM) -> BOOL {
        MONITORS.with(|m| m.borrow_mut().push(hmon));
        TRUE
    }

    MONITORS.with(|m| m.borrow_mut().clear());
    let ok = unsafe { EnumDisplayMonitors(HDC::default(), None, Some(cb), LPARAM(0)) };
    if ok == BOOL(0) {
        return Vec::new();
    }
    let mut out = Vec::new();
    MONITORS.with(|m| {
        for h in m.borrow().iter() {
            let mut info = unsafe { std::mem::zeroed::<MONITORINFO>() };
            let _ = unsafe { gdi_shim::monitor_info(*h, &mut info) };
            let (dx, _dy) = unsafe { gdi_shim::dpi(*h, MDT_EFFECTIVE_DPI) };
            out.push((dx, true));
        }
    });
    out
}

#[cfg(not(windows))]
pub fn enum_displays() -> Vec<(u32, bool)> {
    Vec::new()
}

/// Собирает список мониторов: WmiMonitorID (производитель/модель/год) +
/// активные и DPI из EnumDisplayMonitors (по порядку следования).
pub fn collect_monitors(wmi_monitors: Vec<MonitorInfo>) -> Vec<MonitorInfo> {
    let displays = enum_displays();
    wmi_monitors
        .into_iter()
        .enumerate()
        .map(|(i, mut m)| {
            m.active = true;
            if let Some((dpi, _)) = displays.get(i) {
                m.dpi = *dpi;
            }
            m
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Сборка инвентаря и статусов источников для одного probe.
// ---------------------------------------------------------------------------

/// Снимок состояния оборудования: инвентарь + статусы источников.
/// Обычные данные (Send+Sync) — можно шарить между потоками движка и WS.
/// Clone намеренно не derives: force — AtomicBool; сам HwState между
/// потоками не клонируется, клонируется только содержимое под Mutex.
#[derive(Debug, Default)]
pub struct HwState {
    pub inventory: HwInventory,
    pub sources: Vec<SourceStatus>,
    pub updated_ts: i64,
    /// Флаг «перепроóbиться по команде refresh_hw».
    pub force: std::sync::atomic::AtomicBool,
}

/// Probe всех источников: возвращает статусы и инвентарь.
/// Вызывается движком на старте и далее раз в hw_probe_interval_s.
/// Статусы ADL/NVML берутся из трейта SensorSource (id/label/priority/probe);
/// `nvml_src = None` — на машине нет адаптера NVIDIA, DLL не загружалась.
pub fn probe_all(
    cfg: &Config,
    adl_src: &dyn SensorSource,
    nvml_src: Option<&dyn SensorSource>,
    pdh_ok: bool,
    reg: &mut SourceRegistry,
) -> HwInventory {
    // Новый probe: сбрасываем статусы прошлого, иначе список и сводка растут
    // с каждым re-probe (баг: на ноутбуке сводка дублировалась 2×, 3×, …).
    reg.begin();
    // 1. Вендоры — до любой загрузки DLL.
    let (mut inv, wmi_err) = wmi::collect_inventory();
    let wmi_ok = wmi_err.is_none();
    // 1a. HAL-идентификация: SMBIOS/CPUID/PCI/драйверы → inv.ident
    //     (заодно подшивает pci_id GPU из SetupAPI).
    ident::collect(&mut inv);
    let gpu_vendors: Vec<String> = inv.gpus.iter().map(|g| g.vendor.clone()).collect();
    let has_intel_gpu = gpu_vendors.iter().any(|v| v == "intel");

    // 2. GPU: NVML только если есть NVIDIA; ADL только если есть AMD.
    match nvml_src {
        Some(s) => {
            let p = s.probe();
            reg.record(SourceStatus::new(
                s.id(),
                s.label_ru(),
                p.status(),
                &p.reason(),
                s.priority(),
            ));
        }
        None => reg.record(SourceStatus::new(
            "nvml",
            "NVIDIA NVML",
            "skipped",
            "нет адаптера NVIDIA",
            20,
        )),
    }
    let adl_p = adl_src.probe();
    reg.record(SourceStatus::new(
        adl_src.id(),
        adl_src.label_ru(),
        adl_p.status(),
        &adl_p.reason(),
        adl_src.priority(),
    ));
    let igcl_probe = if has_intel_gpu {
        Probe::Skipped("Intel IGCL: чтение не реализовано в v1.6".to_string())
    } else {
        Probe::Skipped("нет адаптера Intel".to_string())
    };
    reg.record(SourceStatus::new(
        "igcl",
        "Intel IGCL",
        igcl_probe.status(),
        &igcl_probe.reason(),
        20,
    ));

    // 4. PDH (CPU util/freq) и WMI-инвентарь.
    reg.record(SourceStatus::new(
        "pdh",
        "PDH (CPU util/freq)",
        if pdh_ok { "ok" } else { "unavailable" },
        if pdh_ok { "" } else { "PDH-счётчики не добавлены" },
        30,
    ));
    reg.record(SourceStatus::new(
        "wmi",
        "WMI-инвентарь",
        if wmi_ok { "ok" } else { "unavailable" },
        wmi_err.as_deref().unwrap_or(""),
        40,
    ));

    // 5. Удалённые источники (по умолчанию выключены).
    let remote = crate::sensors::remote::RemoteSource::from_cfg(cfg);
    let rprobe = remote.probe();
    reg.record(SourceStatus::new(
        "remote",
        "Удалённые источники (LHM)",
        rprobe.status(),
        &rprobe.reason(),
        50,
    ));
    if rprobe == Probe::Ok {
        inv.remote = remote.read(cfg.remote_timeout_ms);
    }

    // 6. Мониторы: WmiMonitorID + EnumDisplayMonitors + DPI.
    let wmi_monitors = wmi::collect_monitor_ids();
    inv.monitors = collect_monitors(wmi_monitors);

    // Одна INFO-строка сводки на весь probe; отметка времени — для due().
    reg.log_summary();
    reg.mark_probed();
    inv
}

// ---------------------------------------------------------------------------
// Тесты
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpuid_signature_intel() {
        // "GenuineIntel" — ровно 12 байт подписи CPUID leaf 0.
        let mut b = [0u8; 12];
        b[0..12].copy_from_slice(b"GenuineIntel");
        assert_eq!(cpu_vendor_from_signature(&b), "intel");
    }

    #[test]
    fn cpuid_signature_amd() {
        let mut b = [0u8; 12];
        b[0..12].copy_from_slice(b"AuthenticAMD");
        assert_eq!(cpu_vendor_from_signature(&b), "amd");
    }

    #[test]
    fn cpuid_signature_other() {
        let mut b = [0u8; 12];
        b[0..4].copy_from_slice(b"VIA ");
        assert_eq!(cpu_vendor_from_signature(&b), "other");
    }

    #[test]
    fn pnp_vendor_nvidia() {
        assert_eq!(
            gpu_vendor_from_pnp(r"PCI\VEN_10DE&DEV_2206&SUBSYS_1234&REV_A1"),
            "nvidia"
        );
    }

    #[test]
    fn pnp_vendor_amd_intel() {
        assert_eq!(gpu_vendor_from_pnp(r"PCI\VEN_1002&DEV_73BF"), "amd");
        assert_eq!(gpu_vendor_from_pnp(r"PCI\VEN_8086&DEV_46A6"), "intel");
        assert_eq!(gpu_vendor_from_pnp(""), "other");
    }

    #[test]
    fn probe_line_formats() {
        let mut reg = SourceRegistry::new();
        reg.record(SourceStatus::new("nvml", "NVIDIA NVML", "skipped", "нет адаптера NVIDIA", 20));
        reg.record(SourceStatus::new("adl", "AMD ADL2", "ok", "", 20));
        assert_eq!(
            reg.probe_line(),
            "nvml=skipped(нет адаптера NVIDIA), adl=ok"
        );
    }

    #[test]
    fn registry_reset_between_probes() {
        // Ре-probe не должен копить статусы: begin() сбрасывает список,
        // сводка не растёт с каждым probe (баг дублирования на ноутбуке).
        let mut reg = SourceRegistry::new();
        reg.record(SourceStatus::new("nvml", "NVIDIA NVML", "ok", "", 20));
        reg.record(SourceStatus::new("adl", "AMD ADL2", "skipped", "x", 20));
        assert_eq!(reg.sources.len(), 2);
        reg.begin();
        reg.record(SourceStatus::new("nvml", "NVIDIA NVML", "ok", "", 20));
        reg.record(SourceStatus::new("adl", "AMD ADL2", "skipped", "x", 20));
        assert_eq!(reg.sources.len(), 2);
        assert_eq!(reg.probe_line().matches("nvml=").count(), 1);
    }

    #[test]
    fn probe_status_strings() {
        assert_eq!(Probe::Ok.status(), "ok");
        assert_eq!(Probe::NeedsAdmin.status(), "needs_admin");
        assert_eq!(Probe::Skipped("x".into()).status(), "skipped");
        assert_eq!(Probe::Unavailable("y".into()).status(), "unavailable");
        assert_eq!(Probe::NeedsAdmin.reason(), "нужны права администратора");
    }
}