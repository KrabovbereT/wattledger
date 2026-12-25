//! PDH \GPU Engine(*)\Utilization Percentage (v1.8): 3D / Copy / Compute
//! по каждому адаптеру (LUID из инстанса счётчика).
//!
//! Инстанс имеет вид:
//!   pid_<pid>_luid_0x00000000_0x0001159D_phys_0_eng_0_engtype_3D
//! Суммируем по типу механизма внутри одного LUID, обрезаем 0..100.
//! Если счётчик недоступен (старая Windows / нет GPU-объекта) — available=false,
//! UI показывает «—», а не фиктивные 14/3/91.

use std::collections::HashMap;

use windows::core::PCWSTR;
use windows::Win32::System::Performance::{
    PdhAddCounterW, PdhCollectQueryData, PdhExpandWildCardPathW, PdhGetFormattedCounterValue,
    PdhOpenQueryW, PDH_FMT_DOUBLE, PDH_FMT_COUNTERVALUE,
};

pub const PDH_OK: u32 = 0;
/// Индексы корзин: 0=3D, 1=Copy, 2=Compute.
pub const ENG_3D: usize = 0;
pub const ENG_COPY: usize = 1;
pub const ENG_COMPUTE: usize = 2;

/// Ключ адаптера — пара частей LUID как в имени инстанса PDH
/// (luid_0xAAAAAAAA_0xBBBBBBBB). Порядок парсматривается с DXGI в mod.rs.
pub type LuidKey = (u32, u32);

/// Снимок механизмов GPU за тик.
#[derive(Debug, Clone, Default)]
pub struct GpuEngineSample {
    /// Сумма по всем адаптерам: [3D, Copy, Compute], %.
    pub total: [f64; 3],
    /// По каждому LUID адаптера: [3D, Copy, Compute], %.
    pub by_luid: HashMap<LuidKey, [f64; 3]>,
    /// По каждому LUID адаптера: (выделенная ГБ, shared ГБ) — занято сейчас
    /// (PDH GPU Adapter Memory; DXGI QueryVideoMemoryInfo на части драйверов
    /// возвращает 0, поэтому это основной источник «используется»).
    pub by_luid_vram: HashMap<LuidKey, (f64, f64)>,
}

struct EngineCounter {
    handle: isize,
    luid: LuidKey,
    slot: usize,
}

pub struct PdhGpuCollector {
    query: isize,
    counters: Vec<EngineCounter>,
    /// Wildcard-счётчики памяти GPU: занято сейчас (байты).
    vram_ded: isize,
    vram_shared: isize,
    pub available: bool,
}

/// Парсит «luid_0x00000000_0x0001159D» → (0, 0x1159D).
fn parse_luid(instance: &str) -> Option<LuidKey> {
    let start = instance.find("luid_")? + 5;
    let rest = &instance[start..];
    let a = rest.split("_").next()?;
    let b = rest.split('_').nth(1)?;
    let va = u32::from_str_radix(a.trim_start_matches("0x"), 16).ok()?;
    let vb = u32::from_str_radix(b.trim_start_matches("0x"), 16).ok()?;
    Some((va, vb))
}

/// Парсит engtype из инстанса: «engtype_3D», «engtype_Copy», «engtype_Compute 0».
fn engtype_slot(instance: &str) -> Option<usize> {
    let pos = instance.find("engtype_")? + 8;
    let t = &instance[pos..];
    let first = t
        .split(['_', ' '])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match first.as_str() {
        "3d" => Some(ENG_3D),
        "copy" => Some(ENG_COPY),
        "compute" | "computation" => Some(ENG_COMPUTE),
        _ => None,
    }
}

/// Разбирает путь счётчика «\\machine\GPU Engine(inst)\Utilization Percentage».
fn parse_path(path: &str) -> Option<(LuidKey, usize)> {
    let open = path.find("GPU Engine(")? + "GPU Engine(".len();
    let close = path[open..].find(')')? + open;
    let instance = &path[open..close];
    Some((parse_luid(instance)?, engtype_slot(instance)?))
}

impl PdhGpuCollector {
    pub fn new() -> Self {
        let mut out = Self {
            query: 0,
            counters: Vec::new(),
            vram_ded: 0,
            vram_shared: 0,
            available: false,
        };
        let mut q: isize = 0;
        let code = unsafe { PdhOpenQueryW(PCWSTR::null(), 0usize, &mut q) };
        if code != PDH_OK {
            tracing::warn!("GPU PDH: PdhOpenQueryW 0x{code:08X}");
            return out;
        }
        out.query = q;
        // Память GPU: occupied-байты по каждому адаптеру (LUID в инстансе).
        out.vram_ded = crate::sensors::io_pdh::add_wildcard(
            q,
            r"\GPU Adapter Memory(*)\Dedicated Usage",
        );
        out.vram_shared = crate::sensors::io_pdh::add_wildcard(
            q,
            r"\GPU Adapter Memory(*)\Shared Usage",
        );
        // Раскрываем wildcard: получаем все инстансы GPU Engine.
        // dwflags=0 (PDH_EXPAND_PATH_WILDCARD); при NULL-буфере функция
        // возвращает нужный размер в size.
        let mut size: u32 = 0;
        let code = unsafe {
            PdhExpandWildCardPathW(
                PCWSTR::null(),
                &windows::core::HSTRING::from(r"\GPU Engine(*)\Utilization Percentage"),
                windows::core::PWSTR(std::ptr::null_mut()),
                &mut size,
                0,
            )
        };
        if size == 0 {
            tracing::warn!("GPU PDH: wildcard-раскрытие недоступно (0x{code:08X}) — механизмы будут «—»");
            return out;
        }
        let mut buf: Vec<u16> = vec![0u16; size as usize + 2];
        let code = unsafe {
            PdhExpandWildCardPathW(
                PCWSTR::null(),
                &windows::core::HSTRING::from(r"\GPU Engine(*)\Utilization Percentage"),
                windows::core::PWSTR(buf.as_mut_ptr()),
                &mut size,
                0,
            )
        };
        if code != PDH_OK {
            tracing::warn!("GPU PDH: раскрытие второй фазы 0x{code:08X}");
            return out;
        }
        let text = String::from_utf16_lossy(&buf);
        let mut added = 0usize;
        for path in text.split('\0') {
            if path.is_empty() {
                continue;
            }
            let Some((luid, slot)) = parse_path(path) else {
                continue;
            };
            let mut h: isize = 0;
            let code = unsafe {
                PdhAddCounterW(q, &windows::core::HSTRING::from(path), 0usize, &mut h)
            };
            if code == PDH_OK {
                out.counters.push(EngineCounter {
                    handle: h,
                    luid,
                    slot,
                });
                added += 1;
            }
        }
        out.available = !out.counters.is_empty();
        tracing::info!(
            "GPU PDH: счётчиков механизмов = {added} (доступно: {})",
            out.available
        );
        out
    }

    fn read_double(counter: isize) -> Option<f64> {
        let mut val = unsafe { core::mem::zeroed::<PDH_FMT_COUNTERVALUE>() };
        let code = unsafe {
            PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut val)
        };
        if code != PDH_OK || val.CStatus != PDH_OK {
            return None;
        }
        Some(unsafe { val.Anonymous.doubleValue })
    }

    /// Снимок за тик: PdhCollectQueryData + чтение всех счётчиков.
    pub fn sample(&mut self) -> GpuEngineSample {
        let mut out = GpuEngineSample::default();
        if self.query == 0 {
            return out;
        }
        let code = unsafe { PdhCollectQueryData(self.query) };
        if code != PDH_OK {
            tracing::debug!("GPU PDH: collect 0x{code:08X}");
            return out;
        }
        if self.available {
            for c in &self.counters {
                let Some(v) = Self::read_double(c.handle) else {
                    continue;
                };
                let v = v.clamp(0.0, 100.0);
                out.total[c.slot] += v;
                out.by_luid.entry(c.luid).or_insert([0.0; 3])[c.slot] += v;
            }
            for arr in out.by_luid.values_mut() {
                for v in arr.iter_mut() {
                    *v = (*v).clamp(0.0, 100.0);
                }
            }
            for v in out.total.iter_mut() {
                *v = (*v).clamp(0.0, 100.0);
            }
        }
        // Память GPU: «Dedicated Usage» / «Shared Usage» в байтах → ГБ.
        const GB: f64 = 1024.0 * 1024.0 * 1024.0;
        if self.vram_ded != 0 {
            for (inst, bytes) in crate::sensors::io_pdh::read_array(self.vram_ded) {
                if let Some(luid) = parse_luid(&inst) {
                    out.by_luid_vram.entry(luid).or_default().0 = bytes / GB;
                }
            }
        }
        if self.vram_shared != 0 {
            for (inst, bytes) in crate::sensors::io_pdh::read_array(self.vram_shared) {
                if let Some(luid) = parse_luid(&inst) {
                    out.by_luid_vram.entry(luid).or_default().1 = bytes / GB;
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_engine_instance() {
        let p = r"\\PC\GPU Engine(pid_10984_luid_0x00000000_0x0001159D_phys_0_eng_2_engtype_Compute 0)\Utilization Percentage";
        let (luid, slot) = parse_path(p).expect("parse");
        assert_eq!(luid, (0, 0x1159D));
        assert_eq!(slot, ENG_COMPUTE);
        let p3d = r"\\PC\GPU Engine(pid_1_luid_0x00000000_0x00014B0B_phys_0_eng_0_engtype_3D)\Utilization Percentage";
        let (luid, slot) = parse_path(p3d).expect("parse3d");
        assert_eq!(luid, (0, 0x14B0B));
        assert_eq!(slot, ENG_3D);
    }

    #[test]
    fn ignores_other_engtypes() {
        let p = r"\\PC\GPU Engine(pid_1_luid_0x00000000_0x0001159D_phys_0_eng_4_engtype_Timer 0)\Utilization Percentage";
        assert!(parse_path(p).is_none());
    }
}