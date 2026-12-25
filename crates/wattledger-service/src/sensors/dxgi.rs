//! DXGI-адаптеры (v1.8): VendorId/DeviceId, LUID, общий/выделенная память
//! и ТЕКУЩЕЕ использование через IDXGIAdapter3::QueryVideoMemoryInfo.
//!
//! Используется для: сопоставления PDH LUID ↔ адаптер инвентаря (вендор+устройство),
//! «используется сейчас X / Y ГБ (выделенная)» и «общая (shared): A / B ГБ».
//! Ошибки не фатальны: при недоступности DXGI список пуст, UI показывает «—».

use windows::core::Interface;
use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_DESC1, DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
    DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter1, IDXGIAdapter3,
};

const GB: f64 = 1024.0 * 1024.0 * 1024.0;

/// Один адаптер из DXGI.
#[derive(Debug, Clone, Default)]
pub struct DxgiAdapter {
    pub vendor_id: u32,
    pub device_id: u32,
    /// Лёгкий ключ LUID (LowPart, HighPart) для сопоставления с PDH.
    pub luid_low: u32,
    pub luid_high: u32,
    /// Выделенная память, ГБ (0 — shared/UMDF, например Intel iGPU).
    pub dedicated_gb: f64,
    /// Общая (shared) память, ГБ.
    pub shared_gb: f64,
    /// Текущее использование: выделенная / shared, ГБ.
    pub local_used_gb: f64,
    pub local_total_gb: f64,
    pub non_local_used_gb: f64,
    pub non_local_total_gb: f64,
}

fn luid_key(l: &LUID) -> (u32, u32) {
    (l.LowPart, l.HighPart as u32)
}

fn mem_query(a: &IDXGIAdapter3, group: i32) -> (f64, f64) {
    let g = if group == 0 {
        DXGI_MEMORY_SEGMENT_GROUP_LOCAL
    } else {
        DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL
    };
    let mut info: DXGI_QUERY_VIDEO_MEMORY_INFO = unsafe { core::mem::zeroed() };
    match unsafe { a.QueryVideoMemoryInfo(0, g, &mut info) } {
        Ok(()) => (info.CurrentUsage as f64 / GB, info.Budget.max(info.CurrentUsage) as f64 / GB),
        Err(_) => (0.0, 0.0),
    }
}

/// Список всех DXGI-адаптеров (включая спящие dGPU Optimus).
pub fn collect() -> Vec<DxgiAdapter> {
    let mut out = Vec::new();
    let factory = match unsafe { CreateDXGIFactory1::<windows::Win32::Graphics::Dxgi::IDXGIFactory1>() } {
        Ok(f) => f,
        Err(e) => {
            tracing::warn!("DXGI: CreateDXGIFactory1: {e}");
            return out;
        }
    };
    for i in 0..16u32 {
        let a: IDXGIAdapter1 = match unsafe { factory.EnumAdapters1(i) } {
            Ok(a) => a,
            Err(_) => break,
        };
        let desc: DXGI_ADAPTER_DESC1 = match unsafe { a.GetDesc1() } {
            Ok(d) => d,
            Err(e) => {
                tracing::warn!("DXGI: adapter {i} GetDesc1: {e}");
                continue;
            }
        };
        let mut ad = DxgiAdapter {
            vendor_id: desc.VendorId,
            device_id: desc.DeviceId,
            luid_low: 0,
            luid_high: 0,
            dedicated_gb: desc.DedicatedVideoMemory as f64 / GB,
            shared_gb: desc.SharedSystemMemory as f64 / GB,
            ..Default::default()
        };
        let key = luid_key(&desc.AdapterLuid);
        ad.luid_low = key.0;
        ad.luid_high = key.1;
        // IDXGIAdapter3 (DXGI 1.4) — текущее использование памяти.
        if let Ok(a3) = a.cast::<IDXGIAdapter3>() {
            let (lu, lt) = mem_query(&a3, 0);
            let (nu, nt) = mem_query(&a3, 1);
            ad.local_used_gb = lu;
            ad.local_total_gb = lt;
            ad.non_local_used_gb = nu;
            ad.non_local_total_gb = nt;
        }
        out.push(ad);
    }
    tracing::debug!("DXGI: адаптеров = {}", out.len());
    out
}

/// Подбирает DXGI-адаптер по PCI ID инвентаря ("VEN_10DE&DEV_2206").
pub fn find_by_pci_id<'a>(list: &'a [DxgiAdapter], pci_id: &str) -> Option<&'a DxgiAdapter> {
    let up = pci_id.to_ascii_uppercase();
    let ven = up
        .find("VEN_")
        .and_then(|p| u32::from_str_radix(&up[p + 4..p + 8], 16).ok())?;
    let dev = up
        .find("DEV_")
        .and_then(|p| u32::from_str_radix(&up[p + 4..p + 8], 16).ok())?;
    list.iter().find(|a| a.vendor_id == ven && a.device_id == dev)
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore]
    fn debug_dxgi() {
        for a in super::collect() {
            println!(
                "DXGI ven={:04X} dev={:04X} luid=({},{}) ded={:.2} shared={:.2} localMB={:.1}/{:.1} nonlocalMB={:.1}/{:.1}",
                a.vendor_id, a.device_id, a.luid_low, a.luid_high,
                a.dedicated_gb, a.shared_gb,
                a.local_used_gb * 1024.0, a.local_total_gb * 1024.0,
                a.non_local_used_gb * 1024.0, a.non_local_total_gb * 1024.0
            );
        }
    }

    /// Независимая проверка занятости VRAM через PDH GPU Adapter Memory.
    #[test]
    #[ignore]
    fn debug_gpu_mem_pdh() {
        use windows::core::PCWSTR;
        use windows::Win32::System::Performance::{
            PdhAddEnglishCounterW, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
            PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
        };
        let mut q: isize = 0;
        assert_eq!(unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut q) }, 0);
        let mut h: isize = 0;
        let code = unsafe {
            PdhAddEnglishCounterW(
                q,
                &windows::core::HSTRING::from(r"\GPU Adapter Memory(*)\Dedicated Usage"),
                0,
                &mut h,
            )
        };
        println!("add: 0x{code:08X} h={h}");
        if code != 0 {
            return;
        }
        unsafe { PdhCollectQueryData(q) };
        unsafe { PdhCollectQueryData(q) };
        let mut size: u32 = 0;
        let mut count: u32 = 0;
        unsafe {
            PdhGetFormattedCounterArrayW(
                h,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                Some(std::ptr::null_mut()),
            )
        };
        let mut items =
            vec![unsafe { core::mem::zeroed::<PDH_FMT_COUNTERVALUE_ITEM_W>() }; count as usize];
        unsafe {
            PdhGetFormattedCounterArrayW(
                h,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                Some(items.as_mut_ptr()),
            )
        };
        for it in items.iter().take(count as usize) {
            let name = unsafe { PCWSTR(it.szName.0).to_hstring() }
                .map(|s| s.to_string())
                .unwrap_or_default();
            println!(
                "GPU MEM: {name} = {:.1} MB",
                unsafe { it.FmtValue.Anonymous.doubleValue } / 1024.0 / 1024.0
            );
        }
    }
}

/// Подбирает DXGI-адаптер по вендору (fallback, если PCI ID не распарсился).
pub fn find_by_vendor<'a>(list: &'a [DxgiAdapter], vendor: &str) -> Option<&'a DxgiAdapter> {
    let want: u32 = match vendor {
        "nvidia" => 0x10DE,
        "amd" => 0x1002,
        "intel" => 0x8086,
        _ => return None,
    };
    list.iter().find(|a| a.vendor_id == want)
}