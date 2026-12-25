use serde::{Deserialize, Serialize};

/// Источник значения сенсора. Честная маркировка обязательна:
/// если датчика нет — только `Estimate`, никогда нельзя выдавать оценку за измерение.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CpuSource {
    /// Intel RAPL (MSR)
    #[serde(rename = "rapl")]
    Rapl,
    /// AMD SMU через PawnIO
    #[serde(rename = "smu")]
    Smu,
    /// Windows Energy Meter
    #[serde(rename = "windows")]
    Windows,
    /// Расчётная оценка — честно помечается как «оценка»
    #[serde(rename = "estimate")]
    Estimate,
    /// Сенсоры CPU через AMD ADL PMLog (доступно на APU)
    #[serde(rename = "adl2")]
    Adl2,
}

impl CpuSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            CpuSource::Rapl => "rapl",
            CpuSource::Smu => "smu",
            CpuSource::Windows => "windows",
            CpuSource::Estimate => "estimate",
            CpuSource::Adl2 => "adl2",
        }
    }
    pub fn label_ru(&self) -> &'static str {
        match self {
            CpuSource::Rapl => "Intel RAPL",
            CpuSource::Smu => "AMD SMU (PawnIO)",
            CpuSource::Windows => "Windows Energy Meter",
            CpuSource::Estimate => "оценка",
            CpuSource::Adl2 => "AMD ADL",
        }
    }
}

/// Источник значения мощности GPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GpuSource {
    /// AMD ADL2 (atiadlxx.dll), измерение мощности платы
    #[serde(rename = "adl2")]
    Adl2,
    /// NVIDIA NVML (nvmlDeviceGetPowerUsage)
    #[serde(rename = "nvml")]
    Nvml,
    /// Intel IGCL (ControlLib.dll)
    #[serde(rename = "igcl")]
    Igcl,
    /// Intel/универсальный: PDH GPU Engine + DXGI память (v1.8)
    #[serde(rename = "pdh")]
    Pdh,
    /// Оценка по модели — помечается как «оценка»
    #[serde(rename = "estimate")]
    Estimate,
}

impl Default for GpuSource {
    fn default() -> Self {
        GpuSource::Estimate
    }
}

impl GpuSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            GpuSource::Adl2 => "adl2",
            GpuSource::Nvml => "nvml",
            GpuSource::Igcl => "igcl",
            GpuSource::Pdh => "pdh",
            GpuSource::Estimate => "estimate",
        }
    }
    pub fn label_ru(&self) -> &'static str {
        match self {
            GpuSource::Adl2 => "AMD ADL - плата",
            GpuSource::Nvml => "NVIDIA NVML",
            GpuSource::Igcl => "Intel IGCL",
            GpuSource::Pdh => "Intel PDH/DXGI",
            GpuSource::Estimate => "оценка",
        }
    }
}

/// Процессор: мощность пакетa, температура, загрузка, частота.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CpuReading {
    pub package_w: f64,
    pub temp_c: f64,
    pub load_pct: f64,
    pub freq_ghz: f64,
    pub source: CpuSource,
    /// Загрузка каждого логического ядра, % (PDH Processor(i)\% Processor Time).
    /// Пусто, если счётчики недоступны — UI рисует «—», а не синусоиду.
    #[serde(default)]
    pub cores_pct: Vec<f64>,
}

/// Одна видеокарта. Все поля — реальные значения сенсоров ADL/NVML/PDH/DXGI,
/// включая честные нули в простое (10 МГц ядро, 0 Вт платы).
/// Опциональные поля (None) = «датчик недоступен» — UI показывает «—».
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GpuReading {
    pub id: u32,
    pub board_w: f64,
    pub temp_c: f64,
    pub load_pct: f64,
    pub core_mhz: f64,
    pub mem_mhz: f64,
    pub volt_v: f64,
    pub fan_rpm: f64,
    pub source: GpuSource,
    /// Механизмы GPU, % (PDH \GPU Engine(*)\Utilization, engtype 3D/Copy/Compute).
    #[serde(default)]
    pub engines_3d: Option<f64>,
    #[serde(default)]
    pub engines_copy: Option<f64>,
    #[serde(default)]
    pub engines_compute: Option<f64>,
    /// Выделенная память: занято сейчас / всего, ГБ (DXGI/NVML).
    #[serde(default)]
    pub vram_used_gb: Option<f64>,
    #[serde(default)]
    pub vram_total_gb: Option<f64>,
    /// Общая (shared) память: занято сейчас / всего, ГБ.
    #[serde(default)]
    pub vram_shared_used_gb: Option<f64>,
    #[serde(default)]
    pub vram_shared_total_gb: Option<f64>,
    /// dGPU в спящем режиме (Optimus/MUX): 0 Вт, датчики недоступны.
    #[serde(default)]
    pub sleeping: bool,
}

/// Один накопитель с живой телеметрией (v1.8): PDH PhysicalDisk + инвентарь.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DiskReading {
    pub id: u32,
    pub model: String,
    /// "nvme" | "ssd" | "hdd" | "unknown"
    pub kind: String,
    /// Температура, °C; None — датчик недоступен (UI: «—»).
    #[serde(default)]
    pub temp_c: Option<f64>,
    /// Занятость % Disk Time, 0..100; None — счётчик недоступен.
    #[serde(default)]
    pub load_pct: Option<f64>,
    pub read_bps: f64,
    pub write_bps: f64,
    /// Модельная мощность с поправкой на активность, Вт.
    pub watts: f64,
}

/// Активный физический сетевой адаптер: реальные скорости PDH (v1.8).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NicReading {
    pub name: String,
    pub rx_bps: f64,
    pub tx_bps: f64,
    pub watts: f64,
    pub active: bool,
}

/// Полный снимок телеметрии. JSON-схема — дословно по спецификации:
/// `{"ts":..., "cpu":{"package_w","temp_c","load_pct","freq_ghz","source":"rapl|smu|estimate"},
///   "gpu":[{"id","board_w","temp_c","load_pct","source":"adl2|nvml|igcl|estimate"}],
///   "ram_w","disks_w","nic_w","board_w","psu_eff","ext_w","ac_w","dc_w"}`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Telemetry {
    pub ts: i64,
    pub cpu: CpuReading,
    pub gpu: Vec<GpuReading>,
    pub ram_w: f64,
    pub disks_w: f64,
    pub nic_w: f64,
    pub board_w: f64,
    pub psu_eff: f64,
    pub ext_w: f64,
    /// Количество активных мониторов (Win32, авто-детект).
    pub monitors_count: u32,
    /// Вт на один монитор (настройка пользователя).
    pub monitor_w_per_unit: f64,
    /// Полный объём ОЗУ, ГБ (GlobalMemoryStatusEx, реальное измерение).
    pub ram_total_gb: f64,
    /// Занято ОЗУ, ГБ.
    pub ram_used_gb: f64,
    /// Загрузка ОЗУ, % (0..100).
    pub ram_load_pct: f64,
    pub ac_w: f64,
    pub dc_w: f64,
    /// Живая телеметрия накопителей (v1.8): load/read/write/Вт по PDH PhysicalDisk.
    #[serde(default)]
    pub disks: Vec<DiskReading>,
    /// Активный физический NIC: rx/tx Б/с по PDH Network Interface (v1.8).
    #[serde(default)]
    pub nic: Option<NicReading>,
}

impl Telemetry {
    /// Мощность GPU-суммы.
    pub fn gpu_w(&self) -> f64 {
        self.gpu.iter().map(|g| g.board_w).sum()
    }

    /// DC = CPU Package + GPU Board + RAM + Disks + NIC + Board/VRM/Fans
    pub fn compute_dc(&self) -> f64 {
        dc_parts(self.cpu.package_w, self.gpu_w(), self.ram_w, self.disks_w, self.nic_w, self.board_w)
    }

    /// AC = DC / PSU_Efficiency + Периферия + Мониторы × Вт/монитор
    pub fn compute_ac(&self) -> f64 {
        let ext_total = self.ext_w + self.monitors_count as f64 * self.monitor_w_per_unit;
        crate::power::ac_watts(self.compute_dc(), self.psu_eff, ext_total)
    }

    /// Пересчитывает ac_w/dc_w из компонент (используется сервисом перед отправкой).
    pub fn recalc(&mut self) {
        self.dc_w = self.compute_dc();
        self.ac_w = self.compute_ac();
    }
}

pub fn dc_parts(cpu_w: f64, gpu_w: f64, ram_w: f64, disks_w: f64, nic_w: f64, board_w: f64) -> f64 {
    cpu_w + gpu_w + ram_w + disks_w + nic_w + board_w
}

/// Строка, которую UI показывает как источник CPU.
pub fn cpu_source_label(src: CpuSource) -> &'static str {
    src.label_ru()
}

pub fn gpu_source_label(src: GpuSource) -> &'static str {
    src.label_ru()
}

/// Снимок для UI-поля «источник» в компонентах.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentSensor {
    pub component: String,
    pub sensor: String,
    pub source_label: String,
    pub is_estimate: bool,
    pub watts: f64,
}

// ---------------------------------------------------------------------------
// Обнаружение оборудования (v1.6): статусы источников и инвентарь.
// Всё опционально и только добавляется к существующим полям WS-контракта.
// ---------------------------------------------------------------------------

/// Статус probe одного источника в реестре.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceStatus {
    /// Короткий id источника: "nvml", "adl", "pdh", "wmi", "rapl", "remote:lhm"…
    pub id: String,
    /// Человекочитаемое имя для UI.
    pub label: String,
    /// "ok" | "unavailable" | "needs_admin" | "skipped" | "error".
    pub status: String,
    /// Причина недоступности/пропуска (для UI и лога probe-сводки).
    #[serde(default)]
    pub reason: String,
    /// Приоритет источника (меньше — выше).
    #[serde(default)]
    pub priority: u32,
}

impl SourceStatus {
    pub fn new(id: &str, label: &str, status: &str, reason: &str, priority: u32) -> Self {
        Self {
            id: id.to_string(),
            label: label.to_string(),
            status: status.to_string(),
            reason: reason.to_string(),
            priority,
        }
    }
}

/// Планка ОЗУ (Win32_PhysicalMemory).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RamModule {
    #[serde(default)]
    pub slot: String,
    #[serde(default)]
    pub manufacturer: String,
    #[serde(default)]
    pub part_number: String,
    /// Объём, ГБ.
    #[serde(default)]
    pub capacity_gb: f64,
    /// Частота, МГц.
    #[serde(default)]
    pub speed_mhz: u32,
    /// Тип (DDR3/DDR4/DDR5) по SMBIOS MemoryType, если доступен.
    #[serde(default)]
    pub memory_type: String,
}

/// Диск (Win32_DiskDrive).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DiskInfo {
    #[serde(default)]
    pub model: String,
    /// Номер PhysicalDisk (DeviceID "\\.\PHYSICALDRIVE4" → 4) для PDH-сопоставления.
    #[serde(default)]
    pub number: u32,
    #[serde(default)]
    pub interface: String,
    #[serde(default)]
    pub media_type: String,
    /// Объём, ГБ.
    #[serde(default)]
    pub size_gb: f64,
    /// SMART-статус: "available" | "none" | "unknown".
    #[serde(default)]
    pub smart: String,
    /// Тип носителя для модели мощности: "hdd" | "ssd" | "nvme" | "unknown".
    /// Заполняется из MSFT_PhysicalDisk (MediaType) + эвристики модели.
    #[serde(default)]
    pub rotation: String,
}

/// Сетевой адаптер (Win32_NetworkAdapter).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NetInfo {
    #[serde(default)]
    pub name: String,
    /// Имя драйвера/описания адаптера (Win32_NetworkAdapter.Name) — именно
    /// его PDH показывает как инстанс «Network Interface» (может отличаться
    /// от NetConnectionID, например «Intel[R] I211 …» против «Ethernet»).
    #[serde(default)]
    pub driver_name: String,
    #[serde(default)]
    pub mac: String,
    /// Скорость линка, Мбит/с (0 — нет линка).
    #[serde(default)]
    pub speed_mbps: u64,
    /// Соединение установлено (NetConnectionStatus == 2 или NetEnabled).
    #[serde(default)]
    pub connected: bool,
    /// Физический адаптер (не виртуальный).
    #[serde(default)]
    pub physical: bool,
}

/// Материнская плата (Win32_BaseBoard).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BoardInfo {
    #[serde(default)]
    pub manufacturer: String,
    #[serde(default)]
    pub product: String,
    #[serde(default)]
    pub version: String,
}

/// BIOS (Win32_BIOS).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BiosInfo {
    #[serde(default)]
    pub manufacturer: String,
    #[serde(default)]
    pub version: String,
    /// Дата выпуска, "ГГГГММДД" из SMBIOS.
    #[serde(default)]
    pub release_date: String,
}

/// Система (Win32_ComputerSystem).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SystemInfo {
    #[serde(default)]
    pub manufacturer: String,
    #[serde(default)]
    pub model: String,
    /// PCSystemType: 1 — десктоп, 2 — ноутбук/планшет.
    #[serde(default)]
    pub pc_system_type: u32,
}

/// Монитор (EnumDisplayMonitors + WmiMonitorID).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MonitorInfo {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub manufacturer: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub year: u32,
    /// Эффективный DPI (GetDpiForMonitor), 0 — неизвестен.
    #[serde(default)]
    pub dpi: u32,
    /// Активен (виден в EnumDisplayMonitors).
    #[serde(default)]
    pub active: bool,
}

/// Батарея (Win32_Battery).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BatteryInfo {
    /// Есть батарея.
    #[serde(default)]
    pub present: bool,
    /// Заряд, % (EstimatedChargeRemaining).
    #[serde(default)]
    pub charge_pct: u32,
    /// Питание от сети (BatteryStatus & 2).
    #[serde(default)]
    pub on_ac: bool,
    /// Статус по SMBIOS (1 — разряд, 2 — сеть и т.п.).
    #[serde(default)]
    pub status_code: u32,
}

/// Идентичность CPU (Win32_Processor + CPUID).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CpuInventory {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub vendor: String,
    /// Номинальная частота, МГц.
    #[serde(default)]
    pub max_mhz: u32,
    /// Логических ядер.
    #[serde(default)]
    pub cores: u32,
}

/// Идентичность GPU (Win32_VideoController + PCI ID).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GpuInventory {
    /// Индекс в телеметрии (gpu[i]).
    #[serde(default)]
    pub index: u32,
    #[serde(default)]
    pub name: String,
    /// "nvidia" | "amd" | "intel" | "other" | "".
    #[serde(default)]
    pub vendor: String,
    /// PCI ID вида "VEN_10DE&DEV_2206".
    #[serde(default)]
    pub pci_id: String,
    /// Адаптер RAM, ГБ (0 — неизвестно).
    #[serde(default)]
    pub adapter_ram_gb: f64,
    #[serde(default)]
    pub driver_version: String,
}

/// PCI-устройство из SetupAPI-энумерации (v1.7 HAL).
/// Класс берётся из SPDRP_CLASS, ID — из первой строки HardwareID.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PciDevice {
    /// Класс устройства: "Display" | "Net" | "SCSIAdapter".
    #[serde(default)]
    pub class: String,
    /// Vendor ID, hex без префикса ("10DE").
    #[serde(default)]
    pub vendor_id: String,
    /// Device ID, hex ("2206").
    #[serde(default)]
    pub device_id: String,
    /// Имя из диспетчера устройств (SPDRP_FRIENDLYNAME).
    #[serde(default)]
    pub name: String,
}

/// Одно значение удалённого источника (LHM WMI / LHM HTTP JSON).
/// `source` — метка вида "remote:http://host:8085/data.json" или "remote:wmi:host".
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RemoteReading {
    #[serde(default)]
    pub source: String,
    /// Класс железа: "CPU" | "GPU" | "Cooling" | …
    #[serde(default)]
    pub hardware: String,
    #[serde(default)]
    pub name: String,
    /// Тип сенсора LHM: "Load" | "Temperature" | "Power" | "Clock" | …
    #[serde(default)]
    pub sensor_type: String,
    #[serde(default)]
    pub value: f64,
}

/// Результаты низкоуровневой идентификации железа (HAL, v1.7):
/// SMBIOS через GetSystemFirmwareTable('RSMB'), CPUID, SetupAPI/PCI-энумерация
/// и состояние слоя драйверов. Всё работает без админ-прав; пустые поля =
/// «нет данных», UI показывает «—».
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IdentInfo {
    /// UUID машины из SMBIOS Type 1 (строка вида 8-4-4-4-12 в hex),
    /// fallback — MachineGuid из реестра. Пустая строка — не определён.
    #[serde(default)]
    pub machine_id: String,
    /// SMBIOS-таблица прочитана (GetSystemFirmwareTable доступен).
    #[serde(default)]
    pub smbios: bool,
    /// CPUID прочитан (x86).
    #[serde(default)]
    pub cpuid: bool,
    /// PCI-энумерация через SetupAPI выполнена.
    #[serde(default)]
    pub pci: bool,
    /// Найденные PCI-устройства (Display/Net/SCSIAdapter) — для профиля.
    #[serde(default)]
    pub pci_devices: Vec<PciDevice>,
    // --- CPU (CPUID) ---
    /// Семейство (с учётом extended family).
    #[serde(default)]
    pub cpu_family: u32,
    /// Модель (с учётом extended model).
    #[serde(default)]
    pub cpu_model: u32,
    /// Stepping.
    #[serde(default)]
    pub cpu_stepping: u32,
    /// Логических процессоров (CPUID leaf 1 EBX[23:16]).
    #[serde(default)]
    pub cpu_logical: u32,
    /// Кэш L2, КБ (0 — неизвестен).
    #[serde(default)]
    pub l2_kb: u32,
    /// Кэш L3, КБ (0 — неизвестен).
    #[serde(default)]
    pub l3_kb: u32,
    /// Поддержка AVX2 (CPUID leaf 7 EBX bit 5).
    #[serde(default)]
    pub avx2: bool,
    /// Поддержка AES-NI (CPUID leaf 1 ECX bit 25).
    #[serde(default)]
    pub aes: bool,
    // --- Слой драйверов ---
    /// Короткая сводка состояния низкоуровневого драйвера (PawnIO/LHM/HVCI).
    #[serde(default)]
    pub driver: String,
    /// Включён ли HVCI/VBS (блокировка неподписанных драйверов).
    #[serde(default)]
    pub hvci: bool,
}

/// Полный инвентарь оборудования. Все поля опциональны по смыслу:
/// пустая строка/пустой список = «нет данных», UI показывает «—».
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HwInventory {
    /// Удалённые источники (пусто, если remote выключен или нет данных).
    #[serde(default)]
    pub remote: Vec<RemoteReading>,
    #[serde(default)]
    pub cpu: CpuInventory,
    #[serde(default)]
    pub gpus: Vec<GpuInventory>,
    #[serde(default)]
    pub ram_modules: Vec<RamModule>,
    #[serde(default)]
    pub disks: Vec<DiskInfo>,
    #[serde(default)]
    pub nets: Vec<NetInfo>,
    #[serde(default)]
    pub board: BoardInfo,
    #[serde(default)]
    pub bios: BiosInfo,
    #[serde(default)]
    pub system: SystemInfo,
    #[serde(default)]
    pub monitors: Vec<MonitorInfo>,
    #[serde(default)]
    pub battery: BatteryInfo,
    /// Низкоуровневая идентификация (SMBIOS/CPUID/PCI/драйверы), HAL v1.7.
    #[serde(default)]
    pub ident: IdentInfo,
}
