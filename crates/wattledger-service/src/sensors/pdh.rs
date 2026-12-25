//! PDH-датчики CPU: загрузка, ядра, частота.
//!
//! v1.8: загрузка — `\Processor Information(_Total)\% Processor Time`
//! (PDH сам считает дельты total/idle; результат уже 0..100). При ошибке
//! возвращается предыдущее значение, а не 100%/0. Загрузка ядер —
//! `\Processor(i)\% Processor Time` по каждому логическому ядру (cores_pct).
//!
//! Мощность CPU: на Ryzen нет RAPL, «Processor Energy» на машинах нет —
//! Package Power остаётся моделью по утилизации (source=Estimate), калибровка
//! масштабируется по числу логических ядер. Частота — % Processor Performance
//! × базовая частота (PDH), не константа.

use wattledger_core::model::{CpuReading, CpuSource};
use windows::core::{w, PCWSTR};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCollectQueryData, PdhGetFormattedCounterValue, PdhOpenQueryW,
    PDH_FMT_DOUBLE, PDH_FMT_COUNTERVALUE,
};

/// Модель мощности CPU: idle/max для 16 потоков (Ryzen 7 5800X-калибровка).
pub const CPU_IDLE_W: f64 = 20.0;
pub const CPU_MAX_W: f64 = 105.0;
/// Оценка, если PDH недоступен (честно: Estimate)
pub const CPU_FALLBACK_W: f64 = 55.0;
/// PDH_OK / PDH_CSTATUS_VALID_DATA == 0
pub const PDH_OK: u32 = 0;
/// Максимум счётчиков ядер, которые заведём (защита от абсурдного logical).
pub const MAX_CORE_COUNTERS: u32 = 64;

/// Параметры мощности CPU по числу логических ядер (fallback без сенсоров).
pub fn cpu_params(logical: u32) -> (f64, f64) {
    if logical == 0 {
        return (CPU_IDLE_W, CPU_MAX_W);
    }
    let scale = (logical as f64 / 16.0).clamp(0.25, 3.0);
    (CPU_IDLE_W * scale, CPU_MAX_W * scale)
}

pub struct PdhCollector {
    query: isize,
    util: isize,
    freq: isize,
    perf: isize,
    /// Счётчики загрузки по ядрам, инстанс Processor(i).
    cores: Vec<isize>,
    cores_ready: bool,
    /// Предыдущие значения: при ошибке счётчика отдаём прошлое, а не 100%/0.
    prev_load: Option<f64>,
    prev_cores: Vec<f64>,
    pub available: bool,
    pub last_code: u32,
}

impl PdhCollector {
    pub fn new() -> Self {
        let mut out = Self {
            query: 0,
            util: 0,
            freq: 0,
            perf: 0,
            cores: Vec::new(),
            cores_ready: false,
            prev_load: None,
            prev_cores: Vec::new(),
            available: false,
            last_code: PDH_OK,
        };
        let mut q: isize = 0;
        let code = unsafe { PdhOpenQueryW(PCWSTR::null(), 0usize, &mut q) };
        out.last_code = code;
        if code != PDH_OK {
            tracing::warn!("PDH: PdhOpenQueryW вернул 0x{code:08X}");
            return out;
        }
        out.query = q;
        // Загрузка: % Processor Time (дельты total/idle считает сам PDH).
        let mut util: isize = 0;
        let code = unsafe {
            PdhAddEnglishCounterW(
                q,
                w!(r"\Processor Information(_Total)\% Processor Time"),
                0usize,
                &mut util,
            )
        };
        out.last_code = code;
        if code != PDH_OK {
            tracing::warn!("PDH: % Processor Time не добавлен: 0x{code:08X}");
            return out;
        }
        let mut freq: isize = 0;
        let code = unsafe {
            PdhAddEnglishCounterW(
                q,
                w!(r"\Processor Information(_Total)\Processor Frequency"),
                0usize,
                &mut freq,
            )
        };
        out.last_code = code;
        if code != PDH_OK {
            tracing::warn!("PDH: Processor Frequency не добавлен: 0x{code:08X}");
        }
        out.freq = freq;
        // % Processor Performance: частота = perf% × базовая частота.
        let mut perf: isize = 0;
        let code = unsafe {
            PdhAddEnglishCounterW(
                q,
                w!(r"\Processor Information(_Total)\% Processor Performance"),
                0usize,
                &mut perf,
            )
        };
        out.last_code = code;
        if code != PDH_OK {
            tracing::warn!("PDH: % Processor Performance не добавлен: 0x{code:08X}");
        }
        out.util = util;
        out.perf = perf;
        out.available = true;
        out
    }

    /// Заводит счётчики ядер один раз (когда известно число логических CPU).
    fn ensure_cores(&mut self, logical: u32) {
        if self.cores_ready || !self.available {
            return;
        }
        self.cores_ready = true;
        let n = logical.min(MAX_CORE_COUNTERS);
        for i in 0..n {
            let path = format!(r"\Processor({i})\% Processor Time");
            let mut h: isize = 0;
            let code =
                unsafe { PdhAddEnglishCounterW(self.query, &windows::core::HSTRING::from(&path), 0usize, &mut h) };
            if code == PDH_OK {
                self.cores.push(h);
            } else {
                // Первый неудачный индекс — граница реальных инстансов
                // Processor(i); дальше нет смысла (v1.9.1: защита от 64
                // «мёртвых» плиток на гибридных CPU, где PDH принимает
                // несуществующие инстансы).
                tracing::debug!("PDH: ядро {i} не добавлено: 0x{code:08X} — границы инстансов достигнуты");
                break;
            }
        }
        if self.cores.is_empty() {
            tracing::warn!("PDH: счётчики ядер не добавлены — cores_pct пуст");
        }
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

    /// Снимок CPU: загрузка (с удержанием prev при ошибке), ядра, частота,
    /// мощность-модель. Температура — 0.0 (её подставляет ADL PMLog на APU;
    /// UI трактует 0 как «—»).
    pub fn cpu(&mut self, logical: u32) -> CpuReading {
        if !self.available {
            return CpuReading {
                package_w: CPU_FALLBACK_W,
                temp_c: 0.0,
                load_pct: self.prev_load.unwrap_or(0.0),
                freq_ghz: 0.0,
                source: CpuSource::Estimate,
                cores_pct: Vec::new(),
            };
        }
        self.ensure_cores(logical);
        let code = unsafe { PdhCollectQueryData(self.query) };
        self.last_code = code;
        if code != PDH_OK {
            tracing::warn!("PDH: PdhCollectQueryData вернул 0x{code:08X}");
            // Ошибка collect — держим предыдущие значения (не 100%, не 0).
            let (idle_w, max_w) = cpu_params(logical);
            let util = self.prev_load.unwrap_or(0.0);
            return CpuReading {
                package_w: idle_w + util / 100.0 * (max_w - idle_w),
                temp_c: 0.0,
                load_pct: util,
                freq_ghz: 0.0,
                source: CpuSource::Estimate,
                cores_pct: self.prev_cores.clone(),
            };
        }
        // Загрузка: clamp 0..100; при ошибке — предыдущее значение.
        let util = Self::read_double(self.util)
            .map(|v| v.clamp(0.0, 100.0));
        let util = match util {
            Some(v) => v,
            None => {
                tracing::debug!("PDH: % Processor Time недоступен — держим prev");
                self.prev_load.unwrap_or(0.0)
            }
        };
        self.prev_load = Some(util);
        // Ядра.
        let handles = self.cores.clone();
        let prev = self.prev_cores.clone();
        let mut cores: Vec<f64> = Vec::with_capacity(handles.len());
        for (i, &h) in handles.iter().enumerate() {
            let v = Self::read_double(h)
                .map(|x| x.clamp(0.0, 100.0))
                .unwrap_or_else(|| prev.get(i).copied().unwrap_or(0.0));
            cores.push(v);
        }
        if !cores.is_empty() {
            self.prev_cores = cores.clone();
        }
        let base_mhz = Self::read_double(self.freq).unwrap_or(0.0);
        let perf = Self::read_double(self.perf).unwrap_or(0.0).clamp(0.0, 1000.0);
        let freq_ghz = if base_mhz > 0.0 && perf > 0.0 {
            perf / 100.0 * base_mhz / 1000.0
        } else if base_mhz > 0.0 {
            base_mhz / 1000.0
        } else {
            0.0
        };
        let (idle_w, max_w) = cpu_params(logical);
        let package_w = idle_w + util / 100.0 * (max_w - idle_w);
        tracing::debug!(
            "PDH: загрузка={:.1} %, ядер={} , базовая={:.0} МГц, perf={:.0} %, частота={:.2} ГГц, пакет={:.1} Вт",
            util, cores.len(), base_mhz, perf, freq_ghz, package_w
        );
        CpuReading {
            package_w,
            temp_c: 0.0,
            load_pct: util,
            freq_ghz,
            source: CpuSource::Estimate,
            cores_pct: cores,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_params_scaling() {
        assert_eq!(cpu_params(0), (CPU_IDLE_W, CPU_MAX_W));
        assert_eq!(cpu_params(16), (20.0, 105.0));
        assert_eq!(cpu_params(8), (10.0, 52.5));
        assert_eq!(cpu_params(4), (5.0, 26.25));
        assert_eq!(cpu_params(2), (5.0, 26.25));
        assert_eq!(cpu_params(64), (60.0, 315.0));
    }
}