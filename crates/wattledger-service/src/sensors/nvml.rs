//! NVIDIA NVML через libloading (nvml.dll), без вендорных dev-пакетов.
//!
//! Загружается ТОЛЬКО если на машине обнаружен адаптер NVIDIA (вендор из
//! PNPDeviceID Win32_VideoController до загрузки DLL). Пути поиска:
//! System32 (PATH), System32 явно, `Program Files\NVIDIA Corporation\NVSMI`.
//!
//! Чтение отделено от загрузки трейтом `NvmlApi`: юнит-тесты строят readings
//! из мока и не требуют настоящей NVIDIA-видеокарты.

use std::ffi::{c_char, c_int, c_void};

use libloading::Library;
use wattledger_core::model::{GpuReading, GpuSource};

pub const NVML_TEMPERATURE_GPU: u32 = 0;
pub const NVML_CLOCK_GRAPHICS: u32 = 0;
pub const NVML_CLOCK_MEM: u32 = 2;
/// Буфер имени устройства в API NVML.
pub const NVML_NAME_BUF: usize = 64;

/// Снимок одного GPU из NVML (в человеческих единицах).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NvmlGpuData {
    pub name: String,
    /// Мощность платы, Вт.
    pub power_w: f64,
    pub temp_c: f64,
    /// Загрузка ядра, %.
    pub load_pct: f64,
    /// Загрузка памяти, %.
    pub mem_load_pct: f64,
    pub core_mhz: f64,
    pub mem_mhz: f64,
    pub fan_rpm: f64,
}

/// Абстракция над NVML для моков в тестах.
pub trait NvmlApi {
    fn device_count(&self) -> u32;
    fn device(&self, index: u32) -> Option<NvmlGpuData>;
    /// Память GPU: (всего байт, занято байт). По умолчанию — нет данных.
    fn memory(&self, _index: u32) -> Option<(u64, u64)> {
        None
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlUtilization {
    gpu: c_int,
    memory: c_int,
}

type FnInit = unsafe extern "system" fn() -> c_int;
type FnCount = unsafe extern "system" fn(*mut c_int) -> c_int;
type FnHandle = unsafe extern "system" fn(c_int, *mut *mut c_void) -> c_int;
type FnName = unsafe extern "system" fn(*mut c_void, *mut c_char, c_int) -> c_int;
type FnPower = unsafe extern "system" fn(*mut c_void, *mut c_int) -> c_int;
type FnTemp = unsafe extern "system" fn(*mut c_void, c_int, *mut c_int) -> c_int;
type FnUtil = unsafe extern "system" fn(*mut c_void, *mut NvmlUtilization) -> c_int;
type FnClock = unsafe extern "system" fn(*mut c_void, c_int, *mut c_int) -> c_int;
type FnFan = unsafe extern "system" fn(*mut c_void, *mut c_int) -> c_int;
type FnMemInfo = unsafe extern "system" fn(*mut c_void, *mut NvmlMemory) -> c_int;

/// Загруженная nvml.dll с живым контекстом.
pub struct NvmlLib {
    /// Хранится намеренно: пока NvmlLib жив, nvml.dll остаётся замапленной,
    /// иначе скопированные fn-указатели повиснут. Не читается после new().
    #[allow(dead_code)]
    lib: Library,
    f_count: FnCount,
    f_handle: FnHandle,
    f_name: FnName,
    f_power: FnPower,
    f_temp: FnTemp,
    f_util: FnUtil,
    f_clock: FnClock,
    f_fan: FnFan,
    /// nvmlDeviceGetMemoryInfo (необязательный: может отсутствовать в старой DLL).
    f_mem: Option<FnMemInfo>,
}

impl NvmlLib {
    /// Пытается загрузить nvml.dll по списку путей и инициализировать NVML.
    pub fn new() -> Result<Self, String> {
        let paths = nvml_paths();
        let mut last_err = String::from("nvml.dll не найден");
        let mut lib: Option<Library> = None;
        for p in &paths {
            match unsafe { Library::new(p) } {
                Ok(l) => {
                    lib = Some(l);
                    break;
                }
                Err(e) => last_err = format!("{}: {e}", p),
            }
        }
        let lib = match lib {
            Some(l) => l,
            None => return Err(last_err),
        };
        // Init: nvmlInit_v2, иначе старый nvmlInit.
        let init: FnInit = unsafe {
            lib.get(b"nvmlInit_v2\0")
                .map(|s| *s)
                .or_else(|_| lib.get(b"nvmlInit\0").map(|s| *s))
                .map_err(|e| format!("nvmlInit: {e}"))?
        };
        let code = unsafe { init() };
        if code != 0 {
            return Err(format!("nvmlInit вернул код {code}"));
        }
        let f_count: FnCount = get_sym(&lib, b"nvmlDeviceGetCount_v2\0")?;
        let f_handle: FnHandle = get_sym(&lib, b"nvmlDeviceGetHandleByIndex_v2\0")?;
        let f_name: FnName = get_sym(&lib, b"nvmlDeviceGetName\0")?;
        let f_power: FnPower = get_sym(&lib, b"nvmlDeviceGetPowerUsage\0")?;
        let f_temp: FnTemp = get_sym(&lib, b"nvmlDeviceGetTemperature\0")?;
        let f_util: FnUtil = get_sym(&lib, b"nvmlDeviceGetUtilizationRates\0")?;
        let f_clock: FnClock = get_sym(&lib, b"nvmlDeviceGetClockInfo\0")?;
        let f_fan: FnFan = get_sym(&lib, b"nvmlDeviceGetFanSpeed\0")?;
        let f_mem: Option<FnMemInfo> = unsafe {
            lib.get::<FnMemInfo>(b"nvmlDeviceGetMemoryInfo_v2\0")
                .map(|s| *s)
                .or_else(|_| lib.get::<FnMemInfo>(b"nvmlDeviceGetMemoryInfo\0").map(|s| *s))
                .ok()
        };
        Ok(Self {
            lib,
            f_count,
            f_handle,
            f_name,
            f_power,
            f_temp,
            f_util,
            f_clock,
            f_fan,
            f_mem,
        })
    }
}

/// Загрузка экспорта из nvml.dll с понятной ошибкой.
/// T — только функции-указатели (Copy), поэтому bound допустим.
fn get_sym<T: Copy>(lib: &Library, name: &[u8]) -> Result<T, String> {
    unsafe { lib.get::<T>(name) }
        .map(|s| *s)
        .map_err(|e| format!("{}: {e}", String::from_utf8_lossy(name)))
}

fn nvml_paths() -> Vec<String> {
    let mut v = vec!["nvml.dll".to_string()];
    v.push("C:\\Windows\\System32\\nvml.dll".to_string());
    v.push(format!(
        "{}\\NVIDIA Corporation\\NVSMI\\nvml.dll",
        std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".into())
    ));
    v
}

impl NvmlApi for NvmlLib {
    fn device_count(&self) -> u32 {
        let mut n: c_int = 0;
        let code = unsafe { (self.f_count)(&mut n) };
        if code == 0 && n > 0 {
            n as u32
        } else {
            0
        }
    }

    fn device(&self, index: u32) -> Option<NvmlGpuData> {
        let mut h: *mut c_void = core::ptr::null_mut();
        if unsafe { (self.f_handle)(index as c_int, &mut h) } != 0 || h.is_null() {
            return None;
        }
        let mut name = [0i8; NVML_NAME_BUF];
        let name_ok = unsafe { (self.f_name)(h, name.as_mut_ptr(), NVML_NAME_BUF as c_int) } == 0;
        let name_str = if name_ok {
            let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
            String::from_utf8_lossy(&name[..end]
                .iter()
                .map(|b| *b as u8)
                .collect::<Vec<u8>>())
                .into_owned()
        } else {
            String::new()
        };
        let mut power_mv: c_int = 0;
        let power_w = if unsafe { (self.f_power)(h, &mut power_mv) } == 0 && power_mv >= 0 {
            power_mv as f64 / 1000.0
        } else {
            0.0
        };
        let mut temp: c_int = 0;
        let temp_c = if unsafe { (self.f_temp)(h, NVML_TEMPERATURE_GPU as c_int, &mut temp) } == 0
            && temp >= 0
        {
            temp as f64
        } else {
            0.0
        };
        let mut util = NvmlUtilization::default();
        let (load, mem_load) = if unsafe { (self.f_util)(h, &mut util) } == 0 {
            (util.gpu as f64, util.memory as f64)
        } else {
            (0.0, 0.0)
        };
        let mut core: c_int = 0;
        let core_mhz = if unsafe { (self.f_clock)(h, NVML_CLOCK_GRAPHICS as c_int, &mut core) } == 0
            && core > 0
        {
            core as f64
        } else {
            0.0
        };
        let mut mem: c_int = 0;
        let mem_mhz = if unsafe { (self.f_clock)(h, NVML_CLOCK_MEM as c_int, &mut mem) } == 0
            && mem > 0
        {
            mem as f64
        } else {
            0.0
        };
        let mut fan: c_int = 0;
        let fan_rpm = if unsafe { (self.f_fan)(h, &mut fan) } == 0 && fan >= 0 {
            fan as f64
        } else {
            0.0
        };
        Some(NvmlGpuData {
            name: name_str,
            power_w,
            temp_c,
            load_pct: load,
            mem_load_pct: mem_load,
            core_mhz,
            mem_mhz,
            fan_rpm,
        })
    }

    fn memory(&self, index: u32) -> Option<(u64, u64)> {
        let f = self.f_mem?;
        let mut h: *mut c_void = core::ptr::null_mut();
        if unsafe { (self.f_handle)(index as c_int, &mut h) } != 0 || h.is_null() {
            return None;
        }
        let mut m = NvmlMemory::default();
        if unsafe { f(h, &mut m) } != 0 {
            return None;
        }
        Some((m.total, m.used))
    }
}

/// Собирает GPU-чтения из любого NvmlApi (реальный или мок).
/// id — индекс устройства в NVML (в инвентаре inv_idx); чтение по этому же id.
pub fn build_readings(api: &dyn NvmlApi, ids: &[u32]) -> Vec<GpuReading> {
    let mut out = Vec::new();
    for id in ids {
        let d = api.device(*id).unwrap_or_default();
        let mem = api.memory(*id);
        let const_gb = 1024.0f64 * 1024.0f64 * 1024.0f64;
        out.push(GpuReading {
            id: *id,
            board_w: d.power_w,
            temp_c: d.temp_c,
            load_pct: d.load_pct,
            core_mhz: d.core_mhz,
            mem_mhz: d.mem_mhz,
            volt_v: 0.0,
            fan_rpm: d.fan_rpm,
            source: GpuSource::Nvml,
            vram_total_gb: mem.map(|(t, _)| t as f64 / const_gb),
            vram_used_gb: mem.map(|(_, u)| u as f64 / const_gb),
            ..Default::default()
        });
    }
    out
}



// ---------------------------------------------------------------------------
// Тесты с мок-NVML.
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    struct MockNvml {
        devs: Vec<NvmlGpuData>,
    }
    impl NvmlApi for MockNvml {
        fn device_count(&self) -> u32 {
            self.devs.len() as u32
        }
        fn device(&self, index: u32) -> Option<NvmlGpuData> {
            self.devs.get(index as usize).cloned()
        }
    }

    #[test]
    fn mock_readings_map_to_gpu_reading() {
        let mock = MockNvml {
            devs: vec![NvmlGpuData {
                name: "NVIDIA GeForce RTX 3080".into(),
                power_w: 210.5,
                temp_c: 61.0,
                load_pct: 42.0,
                mem_load_pct: 30.0,
                core_mhz: 1800.0,
                mem_mhz: 9501.0,
                fan_rpm: 1200.0,
            }],
        };
        let r = build_readings(&mock, &[0]);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].board_w, 210.5);
        assert_eq!(r[0].temp_c, 61.0);
        assert_eq!(r[0].source, GpuSource::Nvml);
        assert_eq!(r[0].core_mhz, 1800.0);
    }

    #[test]
    fn missing_device_is_zeroed_not_panic() {
        let mock = MockNvml { devs: vec![] };
        let r = build_readings(&mock, &[0, 1]);
        assert_eq!(r.len(), 2);
        assert_eq!(r[1].board_w, 0.0);
        assert_eq!(r[1].source, GpuSource::Nvml);
    }

    #[test]
    fn nvml_paths_include_system32_and_nvsmi() {
        let p = nvml_paths();
        assert!(p.iter().any(|s| s == "nvml.dll"));
        assert!(p.iter().any(|s| s.contains("System32")));
        assert!(p.iter().any(|s| s.contains("NVSMI")));
    }
}