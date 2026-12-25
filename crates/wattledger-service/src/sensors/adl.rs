//! Клиент AMD ADL SDK (atiadlxx.dll) для измерения мощности GPU.
//!
//! Все структуры и константы сверены с официальными заголовками ADL SDK
//! (GPUOpen-LibrariesAndSDKs/display-library), сохранёнными в vendor/adl/:
//! - ADLSingleSensorData { int supported; int value; }        (adl_structures.h:2976)
//! - ADLPMLogDataOutput { int size; ADLSingleSensorData sensors[ADL_PMLOG_MAX_SENSORS]; } (adl_structures.h:2982)
//! - #define ADL_PMLOG_MAX_SENSORS 256                        (adl_defines.h:1860)
//! - PMLOG_ASIC_POWER = 23 (Вт), PMLOG_BOARD_POWER = 73 (Вт),
//!   PMLOG_TEMPERATURE_EDGE = 8 (°C), PMLOG_INFO_ACTIVITY_GFX = 19 (%) (adl_defines.h)
//! - #define ADL_OK 0

use core::ffi::c_void;
use std::os::raw::c_int;
use libloading::Library;
use wattledger_core::model::{GpuReading, GpuSource};

/// Загрузка экспорта из DLL: lib.get возвращает Symbol, который разыменовывается в fn-указатель.
fn sym<T: Copy>(lib: &Library, name: &[u8]) -> Option<T> {
    unsafe { lib.get::<T>(name).ok().map(|s| *s) }
}

pub const ADL_OK: c_int = 0;
pub const ADL_MAX_PATH: usize = 256;
pub const ADL_PMLOG_MAX_SENSORS: usize = 256;
pub const PMLOG_TEMPERATURE_EDGE: usize = 8;
pub const PMLOG_INFO_ACTIVITY_GFX: usize = 19;
pub const PMLOG_ASIC_POWER: usize = 23;
pub const PMLOG_BOARD_POWER: usize = 73;
pub const PMLOG_CLK_GFXCLK: usize = 1;
pub const PMLOG_CLK_MEMCLK: usize = 2;
pub const PMLOG_FAN_RPM: usize = 14;
pub const PMLOG_FAN_PERCENTAGE: usize = 15;
pub const PMLOG_GFX_VOLTAGE: usize = 21;
pub const PMLOG_TEMPERATURE_CPU: usize = 32;
pub const PMLOG_CPU_POWER: usize = 33;
pub const GPU_ESTIMATE_W: f64 = 128.0;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct AdlSingleSensorData {
    pub supported: c_int,
    pub value: c_int,
}

#[repr(C)]
pub struct AdlPmlogDataOutput {
    pub size: c_int,
    pub sensors: [AdlSingleSensorData; ADL_PMLOG_MAX_SENSORS],
}

#[repr(C)]
#[derive(Clone)]
pub struct AdlAdapterInfo {
    pub i_size: c_int,
    pub i_adapter_index: c_int,
    pub str_udid: [u8; ADL_MAX_PATH],
    pub i_bus_number: c_int,
    pub i_device_number: c_int,
    pub i_function_number: c_int,
    pub i_vendor_id: c_int,
    pub str_adapter_name: [u8; ADL_MAX_PATH],
    pub str_display_name: [u8; ADL_MAX_PATH],
    pub i_present: c_int,
    pub i_exist: c_int,
    pub str_driver_path: [u8; ADL_MAX_PATH],
    pub str_driver_path_ext: [u8; ADL_MAX_PATH],
    pub str_pnp_string: [u8; ADL_MAX_PATH],
    pub ios_display_index: c_int,
}

type AdlMallocCb = unsafe extern "system" fn(i_size: c_int) -> *mut c_void;
type FnMainCreate = unsafe extern "system" fn(cb: AdlMallocCb, i_enum: c_int, ctx: *mut *mut c_void) -> c_int;
type FnNumAdapters = unsafe extern "system" fn(ctx: *mut c_void, count: *mut c_int) -> c_int;
type FnAdapterInfo = unsafe extern "system" fn(ctx: *mut c_void, info: *mut AdlAdapterInfo, input_size: c_int) -> c_int;
type FnActiveGet = unsafe extern "system" fn(ctx: *mut c_void, idx: c_int, active: *mut c_int) -> c_int;
type FnPmLogGet = unsafe extern "system" fn(ctx: *mut c_void, idx: c_int, out: *mut AdlPmlogDataOutput) -> c_int;
type FnOd6Power = unsafe extern "system" fn(ctx: *mut c_void, idx: c_int, power_type: c_int, out: *mut c_int) -> c_int;

/// Выделение памяти по запросу ADL: void* (__stdcall *ADL_MAIN_MALLOC_CALLBACK)(int iSize)
///
/// На практике atiadlxx.dll для используемых нами вызовов (Main_Control_Create,
/// PMLog_GetData) этот колбэк не дергает и аллоцирует внутренними аллокаторами,
/// поэтому выходных буферов от ADL мы не освобождаем (освобождать чужую память
/// нельзя). Колбэк оставлен как требование сигнатуры ADL2_Main_Control_Create.
extern "system" fn adl_malloc(i_size: c_int) -> *mut c_void {
    if i_size <= 0 {
        return core::ptr::null_mut();
    }
    unsafe {
        std::alloc::alloc(std::alloc::Layout::from_size_align(i_size as usize, 8).unwrap()).cast()
    }
}

fn name_from_bytes(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

pub struct AdlCollector {
    _lib: Option<Library>,
    ctx: *mut c_void,
    pmlog_get: Option<FnPmLogGet>,
    od6_power: Option<FnOd6Power>,
    pub adapter: Option<c_int>,
    pub display_name: String,
    pub last_code: c_int,
    pub status: &'static str,
    cpu_sensors_logged: bool,
}

impl AdlCollector {
    /// Создаёт коллектор. `enabled` — на машине обнаружен адаптер AMD
    /// (вендор определён ДО загрузки DLL через PNPDeviceID/CPUID).
    /// На не-AMD машинах atiadlxx.dll не пробуется вовсе: статус "skipped",
    /// в логе — DEBUG «no AMD adapter», а не WARN.
    pub fn new(enabled: bool) -> Self {
        let mut out = Self {
            _lib: None,
            ctx: core::ptr::null_mut(),
            pmlog_get: None,
            od6_power: None,
            adapter: None,
            display_name: String::new(),
            last_code: -1,
            status: "not-loaded",
            cpu_sensors_logged: false,
        };
        if !enabled {
            out.status = "skipped";
            tracing::debug!("ADL: no AMD adapter — atiadlxx.dll не загружается");
            return out;
        }
        let lib = match unsafe { Library::new("C:\\Windows\\System32\\atiadlxx.dll") } {
            Ok(l) => l,
            Err(e) => {
                // На машине с AMD-адаптером DLL обязана быть: это уже ошибка.
                tracing::warn!("ADL: atiadlxx.dll не загружается: {e}");
                out.status = "dll-load";
                return out;
            }
        };
        let create: FnMainCreate = match unsafe { lib.get(b"ADL2_Main_Control_Create\0") } {
            Ok(s) => *s,
            Err(_) => {
                tracing::warn!("ADL: экспорт ADL2_Main_Control_Create не найден в atiadlxx.dll");
                out.status = "no-create-export";
                return out;
            }
        };
        let mut ctx: *mut c_void = core::ptr::null_mut();
        let code = unsafe { create(adl_malloc, 1, &mut ctx) };
        out.last_code = code;
        if code != ADL_OK {
            tracing::warn!("ADL: ADL2_Main_Control_Create вернул код {code} (ADL_OK=0)");
            out.status = "create-fail";
            return out;
        }
        out.ctx = ctx;

        let num: FnNumAdapters = match sym(&lib, b"ADL2_Adapter_NumberOfAdapters_Get\0") {
            Some(f) => f,
            None => {
                tracing::warn!("ADL: экспорт ADL2_Adapter_NumberOfAdapters_Get не найден");
                out.status = "no-enum-export";
                return out;
            }
        };
        let info: FnAdapterInfo = match sym(&lib, b"ADL2_Adapter_AdapterInfo_Get\0") {
            Some(f) => f,
            None => {
                tracing::warn!("ADL: экспорт ADL2_Adapter_AdapterInfo_Get не найден");
                out.status = "no-enum-export";
                return out;
            }
        };
        let active: FnActiveGet = match sym(&lib, b"ADL2_Adapter_Active_Get\0") {
            Some(f) => f,
            None => {
                tracing::warn!("ADL: экспорт ADL2_Adapter_Active_Get не найден");
                out.status = "no-enum-export";
                return out;
            }
        };
        out.pmlog_get = sym(&lib, b"ADL2_New_QueryPMLogData_Get\0");
        out.od6_power = sym(&lib, b"ADL2_Overdrive6_CurrentPower_Get\0");

        let mut count: c_int = 0;
        let code = unsafe { num(ctx, &mut count) };
        out.last_code = code;
        if code != ADL_OK || count <= 0 {
            tracing::warn!("ADL: NumberOfAdapters_Get вернул код {code}, адаптеров: {count}");
            out.status = "enum-fail";
            return out;
        }
        let entry_size = core::mem::size_of::<AdlAdapterInfo>();
        let mut buf = vec![unsafe { core::mem::zeroed::<AdlAdapterInfo>() }; count as usize];
        for e in &mut buf {
            e.i_size = entry_size as c_int;
        }
        let code = unsafe { info(ctx, buf.as_mut_ptr(), (count as usize * entry_size) as c_int) };
        out.last_code = code;
        if code != ADL_OK {
            tracing::warn!("ADL: AdapterInfo_Get вернул код {code}");
            out.status = "info-fail";
            return out;
        }
        for i in 0..count {
            let mut active_flag: c_int = 0;
            let code = unsafe { active(ctx, i, &mut active_flag) };
            if code == ADL_OK && active_flag == 1 {
                out.adapter = Some(i);
                out.display_name = name_from_bytes(&buf[i as usize].str_display_name);
                tracing::info!("ADL: активный адаптер idx={i} «{}»", out.display_name);
                break;
            }
        }
        if out.adapter.is_none() {
            // В сессии службы (Session 0) ADL сообщает present=0 у адаптеров, но
            // запросы всё равно работают: ниже — fallback-выбор по вендору.
            // Это не ошибка, поэтому INFO, а не WARN (приёмка v1.6: чистый лог).
            tracing::info!(
                "ADL: ни один из {count} адаптеров не заявлен активным (Session 0 службы?), последний код {code} — fallback по вендору"
            );
            for i in 0..count {
                let e = &buf[i as usize];
                tracing::info!(
                    "ADL: адаптер idx={i} vendor=0x{:04X} present={} exist={} «{}»",
                    e.i_vendor_id, e.i_present, e.i_exist, name_from_bytes(&e.str_display_name)
                );
            }
            // ADL возвращает iVendorID как decimal 1002 (0x03EA) для AMD.
            for i in 0..count {
                if buf[i as usize].i_vendor_id == 1002 {
                    out.adapter = Some(i);
                    out.display_name = name_from_bytes(&buf[i as usize].str_display_name);
                    tracing::info!("ADL: выбран AMD-адаптер idx={i} (vendor 1002, без Active_Get)",);
                    break;
                }
            }
        }
        out.status = "ok";
        out._lib = Some(lib);
        out
    }

    /// Один вызов ADL2_New_QueryPMLogData_Get: полный буфер сенсоров.
    fn pmlog(&mut self) -> Option<AdlPmlogDataOutput> {
        let idx = self.adapter?;
        let f = self.pmlog_get?;
        let zero = AdlSingleSensorData { supported: 0, value: 0 };
        let mut out = AdlPmlogDataOutput {
            size: core::mem::size_of::<AdlPmlogDataOutput>() as c_int,
            sensors: [zero; ADL_PMLOG_MAX_SENSORS],
        };
        let code = unsafe { f(self.ctx, idx, &mut out) };
        self.last_code = code;
        if code == ADL_OK {
            Some(out)
        } else {
            tracing::warn!("ADL: ADL2_New_QueryPMLogData_Get вернул код {code} (ADL_OK=0)");
            None
        }
    }

    /// Сенсоры CPU через ADL PMLog (32 = температура °C, 33 = мощность Вт).
    /// На десктопах с дискретной GPU обычно unsupported — тогда None и CPU остаётся оценкой.
    pub fn read_cpu(&mut self) -> Option<(f64, f64)> {
        let out = self.pmlog()?;
        let get = |sensor: usize| -> Option<f64> {
            let s = out.sensors[sensor];
            if s.supported != 0 { Some(s.value as f64) } else { None }
        };
        let temp = get(PMLOG_TEMPERATURE_CPU);
        let power = get(PMLOG_CPU_POWER);
        if !self.cpu_sensors_logged {
            self.cpu_sensors_logged = true;
            tracing::info!(
                "ADL: CPU-сенсоры PMLog: temp32={} power33={} (supported {} / {})",
                temp.map(|v| v as i64).unwrap_or(-1),
                power.map(|v| v as i64).unwrap_or(-1),
                out.sensors[PMLOG_TEMPERATURE_CPU].supported,
                out.sensors[PMLOG_CPU_POWER].supported
            );
        }
        match (temp, power) {
            (Some(t), Some(w)) => Some((t, w)),
            _ => None,
        }
    }

    /// Опрос всех сенсоров ADL за один тик (вызывается каждую секунду).
    /// Порядок: PMLog (частоты/напряжение/обороты/мощность) → Overdrive6 (значение/256) → оценка.
    /// Реальные нули в простое (0 Вт, 10 МГц) отправляются как есть с source=adl2.
    pub fn read_gpu(&mut self, gpu_id: u32) -> GpuReading {
        let idx = match self.adapter {
            Some(i) => i,
            None => {
                tracing::warn!("ADL: нет активного адаптера, GPU = оценка {GPU_ESTIMATE_W} Вт");
                return estimate(gpu_id);
            }
        };
        // 1) PMLog: точная структура, size выставлен, буфер обнулён
        if let Some(out) = self.pmlog() {
            {
                // supported != 0 → значение реальное, принимаем и нули (простой: 0 Вт, 10 МГц)
                let get = |sensor: usize| -> Option<f64> {
                    let s = out.sensors[sensor];
                    if s.supported != 0 { Some(s.value as f64) } else { None }
                };
                let temp = get(PMLOG_TEMPERATURE_EDGE).unwrap_or(0.0);
                let load = get(PMLOG_INFO_ACTIVITY_GFX).unwrap_or(0.0);
                let core = get(PMLOG_CLK_GFXCLK).unwrap_or(0.0);
                let mem = get(PMLOG_CLK_MEMCLK).unwrap_or(0.0);
                let volt = get(PMLOG_GFX_VOLTAGE).map(|v| v / 1000.0).unwrap_or(0.0);
                let fan = get(PMLOG_FAN_RPM).or_else(|| get(PMLOG_FAN_PERCENTAGE)).unwrap_or(0.0);
                let board = get(PMLOG_BOARD_POWER);
                let asic = get(PMLOG_ASIC_POWER);
                let board_w = board.unwrap_or(asic.unwrap_or(0.0));
                let any_supported = board.is_some()
                    || asic.is_some()
                    || out.sensors[PMLOG_TEMPERATURE_EDGE].supported != 0
                    || out.sensors[PMLOG_INFO_ACTIVITY_GFX].supported != 0
                    || out.sensors[PMLOG_CLK_GFXCLK].supported != 0
                    || out.sensors[PMLOG_CLK_MEMCLK].supported != 0;
                tracing::info!(
                    "ADL: плата={:.1} Вт, загрузка={:.0} %, темп={:.0} °C, ядро={:.0} МГц, память={:.0} МГц, напр.={:.3} В, вентилятор={:.0} (board73={} asic23={})",
                    board_w, load, temp, core, mem, volt, fan,
                    board.map(|v| v as i64).unwrap_or(-1),
                    asic.map(|v| v as i64).unwrap_or(-1)
                );
                if any_supported {
                    return GpuReading {
                        id: gpu_id,
                        board_w,
                        temp_c: temp,
                        load_pct: load,
                        core_mhz: core,
                        mem_mhz: mem,
                        volt_v: volt,
                        fan_rpm: fan,
                        source: GpuSource::Adl2,
                        ..Default::default()
                    };
                }
                tracing::debug!("ADL: все сенсоры unsupported");
            }
        }
        // 2) Fallback: Overdrive6, значение делить на 256
        if let Some(f) = self.od6_power {
            let mut raw: c_int = 0;
            let code = unsafe { f(self.ctx, idx, 0, &mut raw) };
            self.last_code = code;
            if code == ADL_OK && raw > 0 {
                tracing::info!("ADL: Overdrive6 raw={raw} → {:.1} Вт", raw as f64 / 256.0);
                return GpuReading {
                    id: gpu_id,
                    board_w: raw as f64 / 256.0,
                    temp_c: 0.0,
                    load_pct: 0.0,
                    core_mhz: 0.0,
                    mem_mhz: 0.0,
                    volt_v: 0.0,
                    fan_rpm: 0.0,
                    source: GpuSource::Adl2,
                    ..Default::default()
                };
            }
            tracing::warn!("ADL: ADL2_Overdrive6_CurrentPower_Get вернул код {code}, raw={raw}");
        }
        // 3) Честная оценка: отсутствие сенсора => Estimate
        estimate(gpu_id)
    }
}

pub fn estimate(gpu_id: u32) -> GpuReading {
    GpuReading {
        id: gpu_id,
        board_w: GPU_ESTIMATE_W,
        temp_c: 0.0,
        load_pct: 0.0,
        core_mhz: 0.0,
        mem_mhz: 0.0,
        volt_v: 0.0,
        fan_rpm: 0.0,
        source: GpuSource::Estimate,
        ..Default::default()
    }
}
