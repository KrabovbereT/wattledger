//! Сборщики телеметрии: ADL/NVML (GPU), PDH (CPU), модельные компоненты
//! (RAM/диски/NIC/board) и реестр источников (hw).
//!
//! Приоритеты GPU на один и тот же адаптер:
//!   NVIDIA → NVML (измерение), AMD → ADL2 (измерение),
//!   иначе   → честная оценка (Estimate), помеченная в UI как «оценка».
//! Вендоры определяются ДО загрузки DLL (hw::cpu_vendor_from_cpuid +
//! PNPDeviceID из Win32_VideoController), поэтому на чужом железе чужие DLL
//! не загружаются вовсе.

pub mod adl;
pub mod dxgi;
pub mod gpu_pdh;
pub mod hw;
pub mod io_pdh;
pub mod misc;
pub mod monitors;
pub mod nvml;
pub mod pdh;
pub mod remote;

use wattledger_core::model::{DiskReading, GpuInventory, GpuReading, GpuSource, HwInventory, NicReading, Telemetry};
use wattledger_core::settings::Config;

use hw::Probe;
use nvml::NvmlApi;

/// Способ получения readings для одной GPU в телеметрии.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GpuMode {
    /// NVIDIA NVML, устройство с индексом inv_idx в NVML.
    Nvml { inv_idx: u32 },
    /// AMD ADL2 (единственный адаптер ADL).
    Adl,
    /// Честная оценка, Вт.
    Estimate(f64),
}

/// Строка плана GPU: какой источник читать для gpu[i] телеметрии.
#[derive(Debug, Clone)]
pub struct GpuPlan {
    pub vendor: String,
    pub mode: GpuMode,
    /// Индекс адаптера в инвентаре (для DXGI/PDH-сопоставления); None — синтетика.
    pub inv_idx: Option<u32>,
}

/// Дообучение чтения v1.8: DXGI (память, LUID) + PDH GPU Engine (3D/Copy/Compute)
/// для ЛЮБОГО адаптера, включая Intel iGPU и спящие dGPU Optimus.
///
/// Демо-констант больше нет: нет данных — остаётся None, UI покажет «—».
fn augment_gpu(
    r: &mut GpuReading,
    g: Option<&GpuInventory>,
    dxgi_list: &[dxgi::DxgiAdapter],
    eng: &gpu_pdh::GpuEngineSample,
) {
    let ad = match g {
        Some(g) => dxgi::find_by_pci_id(dxgi_list, &g.pci_id)
            .or_else(|| dxgi::find_by_vendor(dxgi_list, &g.vendor)),
        None => None,
    };
    let Some(ad) = ad else { return };
    // Память: NVIDIA уже получила её из NVML — не перетираем.
    if r.source != GpuSource::Nvml {
        let total = if ad.dedicated_gb > 0.0 {
            ad.dedicated_gb
        } else {
            ad.local_total_gb
        };
        if total > 0.0 {
            r.vram_total_gb = Some(total);
        }
        if ad.local_used_gb > 0.0 {
            r.vram_used_gb = Some(ad.local_used_gb);
        }
        if ad.non_local_total_gb > 0.0 {
            r.vram_shared_total_gb = Some(ad.non_local_total_gb);
        } else if ad.shared_gb > 0.0 {
            r.vram_shared_total_gb = Some(ad.shared_gb);
        }
        if ad.non_local_used_gb > 0.0 {
            r.vram_shared_used_gb = Some(ad.non_local_used_gb);
        }
    }
    // Механизмы GPU: PDH-инстанс содержит LUID адаптера (порядок слов может
    // отличаться от DXGI — пробуем обе ориентации).
    let key1 = (ad.luid_low, ad.luid_high);
    let key2 = (ad.luid_high, ad.luid_low);
    let engines = eng
        .by_luid
        .get(&key1)
        .or_else(|| eng.by_luid.get(&key2))
        .copied();
    if let Some(e) = engines {
        r.engines_3d = Some(e[0]);
        r.engines_copy = Some(e[1]);
        r.engines_compute = Some(e[2]);
        // Без NVML/ADL-сенсоров загрузка = максимум из механизмов.
        if r.source == GpuSource::Estimate {
            r.load_pct = e.iter().cloned().fold(0.0f64, f64::max);
        }
    }
    // Занятая память: PDH GPU Adapter Memory (DXGI QueryVideoMemoryInfo на
    // части драйверов, например AMD, возвращает CurrentUsage=0). NVML-значения
    // точнее — не перетираем.
    if r.source != GpuSource::Nvml {
        if let Some((ded, sh)) = eng
            .by_luid_vram
            .get(&key1)
            .or_else(|| eng.by_luid_vram.get(&key2))
        {
            if *ded > 0.0 {
                r.vram_used_gb = Some(*ded);
            }
            if *sh > 0.0 {
                r.vram_shared_used_gb = Some(*sh);
            }
        }
    }
    // Честный источник: PDH/DXGI вместо «оценки», если данные реальные.
    if r.source == GpuSource::Estimate && (r.vram_total_gb.is_some() || r.engines_3d.is_some()) {
        r.source = GpuSource::Pdh;
    }
    // Оптимус-сон: NVML отвечает нулями по всем сенсорам — dGPU выключен.
    if r.source == GpuSource::Nvml
        && r.board_w <= 0.01
        && r.temp_c <= 0.01
        && r.fan_rpm <= 0.01
        && r.core_mhz <= 0.01
        && r.load_pct <= 0.01
    {
        r.sleeping = true;
    }
}

/// Реализации трейта SensorSource: probe-статусы для реестра источников.
impl hw::SensorSource for adl::AdlCollector {
    fn id(&self) -> &'static str {
        "adl"
    }
    fn label_ru(&self) -> &'static str {
        "AMD ADL2"
    }
    fn priority(&self) -> u32 {
        20
    }
    fn probe(&self) -> Probe {
        match self.status {
            "ok" => Probe::Ok,
            // new(false) — на машине нет AMD-адаптера, DLL не грузилась.
            "skipped" => Probe::Skipped("no AMD adapter".to_string()),
            s => Probe::Unavailable(format!("ADL: {s}")),
        }
    }
}

impl hw::SensorSource for nvml::NvmlLib {
    fn id(&self) -> &'static str {
        "nvml"
    }
    fn label_ru(&self) -> &'static str {
        "NVIDIA NVML"
    }
    fn priority(&self) -> u32 {
        20
    }
    fn probe(&self) -> Probe {
        if self.device_count() > 0 {
            Probe::Ok
        } else {
            Probe::Unavailable("NVML: устройств не найдено".to_string())
        }
    }
}

/// Оценка для GPU без сенсоров: Intel iGPU ~20 Вт, прочие — как раньше 128 Вт.
pub fn estimate_w_for(vendor: &str) -> f64 {
    if vendor == "intel" {
        20.0
    } else {
        adl::GPU_ESTIMATE_W
    }
}

pub struct Collectors {
    pub adl: adl::AdlCollector,
    pub nvml: Option<nvml::NvmlLib>,
    pub pdh: pdh::PdhCollector,
    /// GPU Engine(*) по LUID (3D/Copy/Compute) — v1.8.
    pub gpu_pdh: gpu_pdh::PdhGpuCollector,
    /// PhysicalDisk(*) + Network Interface(*) — v1.8.
    pub io: io_pdh::IoPdh,
    /// План чтения GPU; пересобирается при каждом probe (hw).
    pub gpu_plan: Vec<GpuPlan>,
}

impl Collectors {
    /// Вендоры — до любой загрузки DLL; затем создаются только нужные collectors.
    pub fn new() -> Self {
        let cpu_vendor = hw::cpu_vendor_from_cpuid();
        let (inv, _err) = hw::wmi::collect_inventory();
        let has_amd = inv.gpus.iter().any(|g| g.vendor == "amd") || cpu_vendor == "amd";
        let has_nvidia = inv.gpus.iter().any(|g| g.vendor == "nvidia");

        let adl = adl::AdlCollector::new(has_amd);
        tracing::info!(
            "ADL: статус инициализации = {} (адаптер: {:?})",
            adl.status,
            adl.adapter
        );
        let nvml = if has_nvidia {
            match nvml::NvmlLib::new() {
                Ok(l) => {
                    tracing::info!("NVML: инициализирован, устройств = {}", l.device_count());
                    Some(l)
                }
                Err(e) => {
                    tracing::warn!("NVML: не удалось инициализировать: {e}");
                    None
                }
            }
        } else {
            tracing::debug!("NVML: no NVIDIA adapter — nvml.dll не загружается");
            None
        };
        let pdh = pdh::PdhCollector::new();
        let gpu_pdh = gpu_pdh::PdhGpuCollector::new();
        let io = io_pdh::IoPdh::new();
        Self {
            adl,
            nvml,
            pdh,
            gpu_pdh,
            io,
            gpu_plan: Vec::new(),
        }
    }

    /// Пересобирает план GPU: сначала измеренные (NVML/ADL), затем оценки
    /// в порядке WMI. Так gpu[0] на гибридном ноутбуке — дискретная карта
    /// с реальным источником, а не iGPU с оценкой.
    pub fn refresh_plan(&mut self, inv: &HwInventory) {
        let mut plan: Vec<GpuPlan> = Vec::new();
        let mut used = vec![false; inv.gpus.len()];
        let mut amd_taken = false;
        // 1) Измеренные: NVML для NVIDIA, ADL для первого AMD-адаптера.
        for (i, g) in inv.gpus.iter().enumerate() {
            match g.vendor.as_str() {
                "nvidia" if self.nvml.is_some() => {
                    used[i] = true;
                    plan.push(GpuPlan {
                        vendor: g.vendor.clone(),
                        mode: GpuMode::Nvml { inv_idx: i as u32 },
                        inv_idx: Some(i as u32),
                    });
                }
                "amd" if self.adl.adapter.is_some() && !amd_taken => {
                    amd_taken = true;
                    used[i] = true;
                    plan.push(GpuPlan {
                        vendor: g.vendor.clone(),
                        mode: GpuMode::Adl,
                        inv_idx: Some(i as u32),
                    });
                }
                _ => {}
            }
        }
        // 2) Остальные адаптеры — честная оценка (+ PDH/DXGI-дополнение).
        for (i, g) in inv.gpus.iter().enumerate() {
            if !used[i] {
                plan.push(GpuPlan {
                    vendor: g.vendor.clone(),
                    mode: GpuMode::Estimate(estimate_w_for(&g.vendor)),
                    inv_idx: Some(i as u32),
                });
            }
        }
        // Если WMI ничего не дал — одна честная оценка, как до v1.6.
        if plan.is_empty() {
            plan.push(GpuPlan {
                vendor: String::new(),
                mode: GpuMode::Estimate(adl::GPU_ESTIMATE_W),
                inv_idx: None,
            });
        }
        tracing::debug!(
            "GPU plan: {}",
            plan.iter()
                .map(|p| format!(
                    "{}:{}",
                    hw::vendor_label_ru(&p.vendor),
                    match p.mode {
                        GpuMode::Nvml { .. } => "nvml".to_string(),
                        GpuMode::Adl => "adl".to_string(),
                        GpuMode::Estimate(w) => format!("estimate {w:.0}W"),
                    }
                ))
                .collect::<Vec<_>>()
                .join(", ")
        );
        self.gpu_plan = plan;
    }

    /// Один снимок телеметрии: измеренные GPU/CPU + модельные компоненты,
    /// затем пересчёт DC/AC по формулам продукта.
    pub fn collect(&mut self, ts: i64, cfg: &Config, inv: &HwInventory) -> Telemetry {
        let mut cpu = self.pdh.cpu(inv.ident.cpu_logical);
        // APU-системы отдают реальные температуру и мощность CPU через ADL PMLog;
        // на дискретных GPU сенсоры unsupported — остаётся честная оценка PDH.
        if let Some((temp, power)) = self.adl.read_cpu() {
            cpu.temp_c = temp;
            cpu.package_w = power;
            cpu.source = wattledger_core::model::CpuSource::Adl2;
        }
        // v1.8: живые данные GPU/дисков/сети: DXGI (память+LUID), PDH Engine,
        // PDH PhysicalDisk(*), PDH Network Interface(*).
        let dxgi_list = dxgi::collect();
        let eng = self.gpu_pdh.sample();
        let phys_nets: Vec<(String, String)> = inv
            .nets
            .iter()
            .filter(|n| n.physical)
            .map(|n| (n.name.clone(), n.driver_name.clone()))
            .collect();
        self.io.ensure_nic(&phys_nets);
        self.io.tick();
        let (disk_io, nic_io) = (self.io.disks_snapshot(), self.io.nic_snapshot());
        tracing::info!(
            "collect: io done (disks={}, nic={})",
            disk_io.len(),
            nic_io.is_some()
        );

        let mut gpu: Vec<GpuReading> = Vec::new();
        for (plan_idx, plan) in self.gpu_plan.iter().cloned().enumerate() {
            let mut r = match plan.mode {
                GpuMode::Nvml { inv_idx } => {
                    match self.nvml.as_ref() {
                        Some(l) => nvml::build_readings(l, &[inv_idx])
                            .into_iter()
                            .next()
                            .expect("build_readings непуст для одного id"),
                        // План строится только при живом NVML; на случай
                        // гонки — честная оценка, а не «0 Вт».
                        None => GpuReading {
                            id: gpu.len() as u32,
                            board_w: estimate_w_for("other"),
                            source: GpuSource::Estimate,
                            ..Default::default()
                        },
                    }
                }
                GpuMode::Adl => self.adl.read_gpu(gpu.len() as u32),
                GpuMode::Estimate(w) => GpuReading {
                    id: gpu.len() as u32,
                    board_w: w,
                    source: GpuSource::Estimate,
                    ..Default::default()
                },
            };
            r.id = gpu.len() as u32;
            let g = plan.inv_idx.and_then(|i| inv.gpus.get(i as usize));
            augment_gpu(&mut r, g, &dxgi_list, &eng);
            tracing::debug!(
                "GPU[{plan_idx}] source={:?}, engines={:?}, vram={:?}/{:?}",
                r.source,
                (r.engines_3d, r.engines_copy, r.engines_compute),
                r.vram_used_gb,
                r.vram_total_gb,
            );
            gpu.push(r);
        }
        tracing::info!("collect: gpu loop done ({} gpu)", gpu.len());
        let (ram_total, ram_used, ram_load) = misc::ram_usage();
        // Диски: типизированная модель по инвентарю (hdd/ssd/nvme);
        // если WMI молчит — внутри прежний fallback через GetLogicalDrives.
        let disks_w_total = misc::disks_w_typed(&inv.disks);
        // Живой ввод-вывод: PDH PhysicalDisk(*) сопоставляем с инвентарём
        // по номеру PhysicalDisk (DiskInfo.number).
        let mut disk_readings: Vec<DiskReading> = Vec::new();
        for d in inv.disks.iter() {
            let row = disk_io.iter().find(|(n, ..)| *n == d.number);
            let (rb, wb, load) = match row {
                Some((_, r, w, l)) => (*r, *w, *l),
                None => (0.0, 0.0, None),
            };
            disk_readings.push(DiskReading {
                id: d.number,
                model: d.model.clone(),
                kind: d.rotation.clone(),
                temp_c: None, // в PDH температуры диска нет — «—»
                load_pct: load,
                read_bps: rb,
                write_bps: wb,
                watts: misc::disk_w_for(&d.rotation),
            });
        }
        if disk_readings.is_empty() {
            for (n, r, w, l) in &disk_io {
                disk_readings.push(DiskReading {
                    id: *n,
                    model: format!("Диск {n}"),
                    kind: "unknown".to_string(),
                    temp_c: None,
                    load_pct: *l,
                    read_bps: *r,
                    write_bps: *w,
                    watts: 0.0,
                });
            }
        }
        // Сеть: активный физический адаптер по данным PDH.
        let nic_w = misc::nic_w(&inv.nets);
        let nic_reading = nic_io.map(|(name, rx, tx)| NicReading {
            name,
            rx_bps: rx,
            tx_bps: tx,
            watts: nic_w,
            active: true,
        });
        let mut t = Telemetry {
            ts,
            cpu,
            gpu,
            ram_w: misc::ram_w(cfg, inv.ram_modules.len()),
            disks_w: disks_w_total,
            nic_w,
            board_w: misc::board_w(cfg),
            disks: disk_readings,
            nic: nic_reading,
            // psu_eff в телеметрии — доля 0.0..1.0 (90 → 0.90)
            psu_eff: wattledger_core::power::norm_eff(cfg.psu_efficiency_pct),
            ext_w: cfg.monitor_periphery_w,
            // Служба в Session 0 не видит десктоп (авто-детект = 1); если
            // пользователь задал счётчик вручную в настройках — верим ему.
            monitors_count: if cfg.monitors_count > 0 {
                cfg.monitors_count
            } else {
                monitors::count()
            },
            monitor_w_per_unit: cfg.monitor_w_per_unit,
            ram_total_gb: ram_total,
            ram_used_gb: ram_used,
            ram_load_pct: ram_load,
            ac_w: 0.0,
            dc_w: 0.0,
        };
        t.recalc();
        tracing::info!("collect: done");
        t
    }
}