//! PDH-датчики ввода-вывода (v1.8): диски PhysicalDisk(*) и сеть
//! Network Interface(*).
//!
//! Диски: инстансы вида «4 C:», «5 X:» — ведущее число есть номер PhysicalDisk
//! из diskmgmt (DeviceID "\\.\PHYSICALDRIVE4"), по нему сопоставляем с
//! инвентарём Win32_DiskDrive (поле DiskInfo.number).
//! Сеть: выбираем активный физический адаптер; PDH показывает имя драйвера
//! («Intel[R] I211 …»), а инвентарь может хранить другое имя подключения
//! («Ethernet») — сверяем и с тем, и с другим (нормализуя скобки/пробелы).
//!
//! Локализация: на не-английских Windows имена объектов PDH переведены, и
//! PdhExpandWildCardPathW с английскими именами ничего не находит. Поэтому
//! используем wildcard-счётчики (PdhAddEnglishCounterW сам переводит имя
//! объекта) и перечисляем инстансы через PdhGetFormattedCounterArrayW.
//! Скорости — байт/с, как в контракте Snapshot.

use std::collections::HashMap;

use windows::core::PCWSTR;
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    PDH_FMT_DOUBLE, PDH_FMT_COUNTERVALUE_ITEM_W,
};

pub const PDH_OK: u32 = 0;

/// Нормализация имени для сравнения «Intel(R) X» ↔ «Intel[R] X».
fn norm_name(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '(' | ')' | '[' | ']' | ' ' | '_' | '-'))
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Из инстанса «4 C:» → Some(4); «_Total» → None.
fn leading_number(instance: &str) -> Option<u32> {
    let num: String = instance.chars().take_while(|c| c.is_ascii_digit()).collect();
    if num.is_empty() {
        None
    } else {
        num.parse().ok()
    }
}

///Wildcard-счётчик: инстанс → значение через PdhGetFormattedCounterArrayW.
pub(crate) fn read_array(counter: isize) -> HashMap<String, f64> {
    let mut out = HashMap::new();
    if counter == 0 {
        return out;
    }
    let item_size = core::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() as u32;
    // До трёх попыток: инстансы могут появлять/исчезать между проходами.
    for _attempt in 0..3 {
        // Первый проход: размер буфера (байты) и число инстансов.
        // Важно: заявленный размер включает не только count×sizeof(item), но и
        // имена инстансов, которые PDH пишет прямо в буфер (szName указывает
        // внутрь него). Выделять только floor(size/sizeof(item)) элементов
        // недостаточно — PDH пишет за конец буфера, разрушая кучу
        // (краш 0xC0000374, v1.8.0).
        let mut size: u32 = 0;
        let mut count: u32 = 0;
        unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                Some(std::ptr::null_mut()),
            )
        };
        if size == 0 || count == 0 {
            return out;
        }
        // Запас на рост имён между проходами, округление вверх до целых
        // элементов.
        let item = item_size.max(1) as usize;
        let cap = ((size as usize) + 256 + item - 1) / item;
        let mut items =
            vec![unsafe { core::mem::zeroed::<PDH_FMT_COUNTERVALUE_ITEM_W>() }; cap];
        // Второй проход: объявляем фактическую ёмкость буфера в байтах.
        let mut cap_in = (cap * item) as u32;
        let mut count2: u32 = 0;
        let code = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut cap_in,
                &mut count2,
                Some(items.as_mut_ptr()),
            )
        };
        if code != PDH_OK {
            tracing::debug!("IO PDH: array 0x{code:08X}");
            continue;
        }
        // Массив вырос между проходами (нужно больше, чем выделили) — повтор.
        if count2 as usize > cap || cap_in as usize > cap * item {
            tracing::debug!("IO PDH: array grew — retry");
            continue;
        }
        for it in items.iter().take(count2 as usize) {
            let name = unsafe { PCWSTR(it.szName.0).to_hstring() }
                .map(|h| h.to_string())
                .unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            out.insert(name, unsafe { it.FmtValue.Anonymous.doubleValue });
        }
        return out;
    }
    out
}

/// Добавляет wildcard-счётчик (английское имя объекта; PDH сам локализует).
pub(crate) fn add_wildcard(query: isize, path: &str) -> isize {
    let mut h: isize = 0;
    let code = unsafe {
        PdhAddEnglishCounterW(query, &windows::core::HSTRING::from(path), 0usize, &mut h)
    };
    if code != PDH_OK {
        tracing::warn!("IO PDH: {path} не добавлен: 0x{code:08X}");
        return 0;
    }
    h
}

/// Выбранный сетевой инстанс: имя PDH + отображаемое имя из инвентаря.
#[derive(Clone)]
struct NicSel {
    instance: String,
    display: String,
}

pub struct IoPdh {
    query: isize,
    /// Wildcard-счётчики дисков (все инстансы PhysicalDisk одним массивом).
    disk_read: isize,
    disk_write: isize,
    disk_idle: isize,
    disks_ready: bool,
    /// Wildcard-счётчики сети.
    nic_rx: isize,
    nic_tx: isize,
    nic: Option<NicSel>,
    nic_ready: bool,
    /// Желаемые адаптеры: (отображаемое имя, имя драйвера).
    wanted: Vec<(String, String)>,
    pub available: bool,
}

impl IoPdh {
    pub fn new() -> Self {
        let mut out = Self {
            query: 0,
            disk_read: 0,
            disk_write: 0,
            disk_idle: 0,
            disks_ready: false,
            nic_rx: 0,
            nic_tx: 0,
            nic: None,
            nic_ready: false,
            wanted: Vec::new(),
            available: false,
        };
        let mut q: isize = 0;
        let code = unsafe { PdhOpenQueryW(PCWSTR::null(), 0usize, &mut q) };
        if code != PDH_OK {
            tracing::warn!("IO PDH: PdhOpenQueryW 0x{code:08X}");
            return out;
        }
        out.query = q;
        out.available = true;
        out
    }

    /// Заводит wildcard-счётчики дисков один раз (инстансы перечисляются
    /// на каждом снимке — диски могут появляться/исчезать).
    pub fn ensure_disks(&mut self) {
        if self.disks_ready || !self.available {
            return;
        }
        self.disks_ready = true;
        self.disk_read = add_wildcard(self.query, r"\PhysicalDisk(*)\Disk Read Bytes/sec");
        self.disk_write = add_wildcard(self.query, r"\PhysicalDisk(*)\Disk Write Bytes/sec");
        self.disk_idle = add_wildcard(self.query, r"\PhysicalDisk(*)\% Idle Time");
        if self.disk_read == 0 && self.disk_write == 0 {
            tracing::warn!("IO PDH: PhysicalDisk(*) недоступен — диски без живых скоростей");
        }
    }

    /// Запоминает желаемые адаптеры: (отображаемое имя, имя драйвера).
    /// Выбор инстанса происходит при первом снимке (когда массив уже наполнен).
    pub fn ensure_nic(&mut self, wanted: &[(String, String)]) {
        if self.nic_ready || !self.available || self.nic.is_some() {
            return;
        }
        self.nic_ready = true;
        self.nic_rx = add_wildcard(self.query, r"\Network Interface(*)\Bytes Received/sec");
        self.nic_tx = add_wildcard(self.query, r"\Network Interface(*)\Bytes Sent/sec");
        if self.nic_rx == 0 && self.nic_tx == 0 {
            tracing::warn!("IO PDH: Network Interface(*) недоступен");
            return;
        }
        self.wanted = wanted.to_vec();
    }

    /// Снимок за тик: PdhCollectQueryData.
    pub fn tick(&mut self) {
        if !self.available {
            return;
        }
        let code = unsafe { PdhCollectQueryData(self.query) };
        if code != PDH_OK {
            tracing::debug!("IO PDH: collect 0x{code:08X}");
        }
    }

    /// По каждому диску: (номер, read B/s, write B/s, загрузка % = 100 - idle).
    pub fn disks_snapshot(&mut self) -> Vec<(u32, f64, f64, Option<f64>)> {
        self.ensure_disks();
        let rd = read_array(self.disk_read);
        let wr = read_array(self.disk_write);
        let id = read_array(self.disk_idle);
        let mut out = Vec::new();
        for (inst, r) in &rd {
            let Some(num) = leading_number(inst) else {
                continue;
            };
            let w = wr.get(inst).copied().unwrap_or(0.0);
            let load = id
                .get(inst)
                .map(|idle| (100.0 - idle.clamp(0.0, 100.0)).clamp(0.0, 100.0));
            out.push((num, r.max(0.0), w.max(0.0), load));
        }
        out
    }

    /// Снимок NIC: (отображаемое имя, rx B/s, tx B/s) либо None.
    /// При первом вызове выбирает инстанс: сначала совпадение с желаемым
    /// именем (сверяя и имя подключения и имя драйвера), иначе первый.
    pub fn nic_snapshot(&mut self) -> Option<(String, f64, f64)> {
        if self.nic.is_none() && self.nic_ready && self.nic_rx != 0 {
            let rx_map = read_array(self.nic_rx);
            let mut first: Option<String> = None;
            let mut picked: Option<(String, String)> = None;
            for inst in rx_map.keys() {
                if inst.eq_ignore_ascii_case("_Total") {
                    continue;
                }
                let norm = norm_name(inst);
                for (display, driver) in &self.wanted {
                    if norm_name(display) == norm || (!driver.is_empty() && norm_name(driver) == norm)
                    {
                        picked = Some((inst.clone(), display.clone()));
                        break;
                    }
                }
                if picked.is_some() {
                    break;
                }
                if first.is_none() {
                    first = Some(inst.clone());
                }
            }
            let chosen = picked
                .map(|(i, d)| NicSel { instance: i, display: d })
                .or_else(|| {
                    first.map(|i| NicSel {
                        instance: i.clone(),
                        display: i,
                    })
                });
            match chosen {
                Some(sel) => {
                    tracing::info!("IO PDH: сетевой адаптер = {}", sel.instance);
                    self.nic = Some(sel);
                }
                None => tracing::warn!("IO PDH: ни одного сетевого инстанса"),
            }
        }
        let sel = self.nic.clone()?;
        let rx = read_array(self.nic_rx)
            .get(&sel.instance)
            .copied()
            .unwrap_or(0.0);
        let tx = read_array(self.nic_tx)
            .get(&sel.instance)
            .copied()
            .unwrap_or(0.0);
        Some((sel.display, rx.max(0.0), tx.max(0.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_disk_instance_number() {
        assert_eq!(leading_number("4 C:"), Some(4));
        assert_eq!(leading_number("0 D:"), Some(0));
        assert_eq!(leading_number("_Total"), None);
        assert_eq!(leading_number("Total"), None);
    }

    #[test]
    fn normalizes_brackets() {
        assert_eq!(
            norm_name("Intel(R) I211 Gigabit Network Connection"),
            norm_name("Intel[R] I211 Gigabit Network Connection")
        );
    }
}