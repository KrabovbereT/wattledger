//! SMBIOS-идентификация через `GetSystemFirmwareTable('RSMB', 0, ...)` —
//! слой IdentificationLayer HAL (v1.7). Работает БЕЗ админ-прав и драйверов:
//! таблица структур SMBIOS отдаётся ядром любому процессу.
//!
//! Отсюда берутся: производитель/модель платы, BIOS, UUID машины
//! (machine_id), сокеты DIMM и параметры модулей (объём, DDR-тип, частота,
//! производитель, part number). Всё это — «паспорт» ПК для профиля в SQLite.
//!
//! Парсер — чистая функция над байтами (тестируется на синтетических буферах);
//! обвязка Win32 отдельно.

/// Тип структуры SMBIOS: BIOS.
const T_BIOS: u8 = 0;
/// Тип структуры SMBIOS: System.
const T_SYSTEM: u8 = 1;
/// Тип структуры SMBIOS: Baseboard.
const T_BASEBOARD: u8 = 2;
/// Тип структуры SMBIOS: Processor.
const T_PROCESSOR: u8 = 4;
/// Тип структуры SMBIOS: Memory Device.
const T_MEM_DEVICE: u8 = 17;

/// Модуль памяти (SMBIOS Type 17).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SmbiosDimm {
    /// Метка слота (Device Locator).
    pub locator: String,
    pub manufacturer: String,
    pub part_number: String,
    /// Объём, ГБ (0 — неизвестен).
    pub size_gb: f64,
    /// Сконфигурированная частота, МТ/с (0 — неизвестна).
    pub speed_mts: u32,
    /// DDR-тип: "DDR3" | "DDR4" | "DDR5" | "LPDDR4" | "" — неизвестен.
    pub ddr: String,
}

/// Процессор (SMBIOS Type 4).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SmbiosCpu {
    pub socket: String,
    pub manufacturer: String,
    pub brand: String,
}

/// Разобранная SMBIOS-таблица.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SmbiosData {
    pub bios_vendor: String,
    pub bios_version: String,
    pub bios_date: String,
    pub system_manufacturer: String,
    pub system_product: String,
    /// UUID машины в каноническом виде 8-4-4-4-12 (hex); "" — не определён
    /// (все нули — типично для ВМ).
    pub machine_uuid: String,
    pub board_manufacturer: String,
    pub board_product: String,
    pub dimms: Vec<SmbiosDimm>,
    pub cpus: Vec<SmbiosCpu>,
}

/// Имя DDR-типа по байту Memory Type из SMBIOS Type 17.
/// Коды — спецификация SMBIOS (сверено с kraterjs/smbios-lib и живыми
/// данными: 0x1A=DDR4, 0x18=DDR3; не путать слегаси-свойством
/// Win32_PhysicalMemory.MemoryType — у него ДРУГАЯ таблица кодов).
/// То же значение отдаёт Win32_PhysicalMemory.SMBIOSMemoryType.
pub fn mem_type_name(b: u8) -> &'static str {
    match b {
        0x01 => "Other",
        0x02 => "Unknown",
        0x03 => "DRAM",
        0x04 => "EDRAM",
        0x05 => "VRAM",
        0x06 => "SRAM",
        0x07 => "RAM",
        0x08 => "ROM",
        0x09 => "FLASH",
        0x0A => "EEPROM",
        0x0B => "FEPROM",
        0x0C => "EPROM",
        0x0D => "CDRAM",
        0x0E => "3DRAM",
        0x0F => "SDRAM",
        0x10 => "SGRAM",
        0x11 => "RDRAM",
        0x12 => "DDR",
        0x13 => "DDR2",
        0x14 => "DDR2 FB-DIMM",
        0x18 => "DDR3",
        0x19 => "FBD2",
        0x1A => "DDR4",
        0x1B => "LPDDR",
        0x1C => "LPDDR2",
        0x1D => "LPDDR3",
        0x1E => "LPDDR4",
        0x1F => "Logical non-volatile device",
        0x20 => "HBM",
        0x21 => "HBM2",
        0x22 => "DDR5",
        0x23 => "LPDDR5",
        0x24 => "HBM3",
        0x25 => "MRDIMM",
        _ => "",
    }
}

/// UUID (16 байт, mixed-endian по SMBIOS) → канонический строковый вид.
/// Все нули → "" (ВМ/нет данных).
///
/// Кодировка SMBIOS: первые три поля (time_low, time_mid, time_hi) — в
/// little-endian, оставшиеся 8 байт (clock_seq/node) — как есть; это ровно
/// то, как UUID хранится в bswap32/bswap16-представлении (ср. QEMU
/// smbios_build.c: uuid encode via bswap).
pub fn format_uuid(b: &[u8]) -> String {
    if b.len() < 16 || b.iter().all(|&x| x == 0) {
        return String::new();
    }
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

/// Набор строк структуры: от `start` до двух подряд нулевых байтов.
fn string_table(buf: &[u8], start: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut p = start;
    while p < buf.len() {
        // Конец таблицы: два нулевых байта подряд.
        if p + 1 < buf.len() && buf[p] == 0 && buf[p + 1] == 0 {
            break;
        }
        let s = p;
        while p < buf.len() && buf[p] != 0 {
            p += 1;
        }
        if p > s {
            if let Ok(t) = std::str::from_utf8(&buf[s..p]) {
                out.push(t.trim().to_string());
            }
        }
        p += 1; // пропустить NUL
    }
    out
}

/// Строка по индексу (1-based; 0 или выход за пределы → "").
fn str_at(strings: &[String], idx: u8) -> String {
    if idx == 0 {
        return String::new();
    }
    strings.get(idx as usize - 1).cloned().unwrap_or_default()
}

/// Смещение начала таблицы структур в буфере.
///
/// GetSystemFirmwareTable('RSMB') возвращает заголовок RawSMBIOSData:
/// [used20_calling_method, major, minor, dmi_revision, DWORD table_len] —
/// структуры идут со смещения 8 (подтверждено живым дампом: SMBIOS 3.3,
/// table_len=2502, буфер 2510 байт). Якоря "_SM32"/"_SM_" встречаются, если
/// буфер пришёл не из RSMB (сырой entry point) — там смещение по полю Length.
fn structures_start(buf: &[u8]) -> usize {
    if buf.len() > 8 {
        let major = buf[1];
        let tbl_len = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]) as usize;
        if (2..=3).contains(&major) && tbl_len > 0 && tbl_len <= buf.len() - 8 {
            return 8;
        }
    }
    if buf.len() > 0x0D && &buf[0..5] == b"_SM32" {
        // Length (смещение 06h) — размер 64-бит entry point'а (обычно 0x18).
        let ep_len = buf[6] as usize;
        if (0x18..buf.len()).contains(&ep_len) {
            return ep_len;
        }
        return 0x18;
    }
    if buf.len() > 4 && &buf[0..4] == b"_SM_" {
        // EntryPointLength (смещение 05h); при мусоре — best effort 0x10.
        let ep_len = buf[5] as usize;
        if (0x10..buf.len()).contains(&ep_len) {
            return ep_len;
        }
        return 0x10;
    }
    0
}

/// Разбор буфера RSMB в типизированные данные. Ошибка одной структуры не
/// роняет остальные: некорректная длина просто завершает обход.
///
/// Ключевое правило раскладки (спецификация SMBIOS + генератор QEMU):
/// поле Length включает 4-байтовый заголовок (type/length/handle), поэтому
/// форматированная область — это [off+4, off+len), а строковая таблица
/// начинается при off+len. Поля спецификации читаются от off: Struct[X] =
/// buf[off+X].
pub fn parse(buf: &[u8]) -> SmbiosData {
    let mut d = SmbiosData::default();
    let mut off = structures_start(buf);
    while off + 4 <= buf.len() {
        let typ = buf[off];
        let len = buf[off + 1] as usize;
        if typ == 127 {
            break; // End-of-table
        }
        if len < 4 {
            break; // битая структура (Length не включает даже заголовок)
        }
        let fmt_end = off + len;
        if fmt_end + 2 > buf.len() {
            break; // строковая таблица не влезает — дальше доверять нечему
        }
        let strings = string_table(buf, fmt_end);
        // fmt[X] = байт по спецификационному смещению X (счёт от type-байта).
        let fmt = &buf[off..fmt_end];
        let u8_at = |i: usize| -> u8 { fmt.get(i).copied().unwrap_or(0) };
        let u16_at = |i: usize| -> u16 {
            u16::from_le_bytes([
                fmt.get(i).copied().unwrap_or(0),
                fmt.get(i + 1).copied().unwrap_or(0),
            ])
        };
        let u32_at = |i: usize| -> u32 {
            let mut a = [0u8; 4];
            for (j, b) in a.iter_mut().enumerate() {
                *b = fmt.get(i + j).copied().unwrap_or(0);
            }
            u32::from_le_bytes(a)
        };

        match typ {
            T_BIOS => {
                d.bios_vendor = str_at(&strings, u8_at(4));
                d.bios_version = str_at(&strings, u8_at(5));
                d.bios_date = str_at(&strings, u8_at(8));
            }
            T_SYSTEM => {
                d.system_manufacturer = str_at(&strings, u8_at(4));
                d.system_product = str_at(&strings, u8_at(5));
                if len >= 0x18 {
                    d.machine_uuid = format_uuid(&buf[off + 8..off + 0x18]);
                }
            }
            T_BASEBOARD => {
                d.board_manufacturer = str_at(&strings, u8_at(4));
                d.board_product = str_at(&strings, u8_at(5));
            }
            T_PROCESSOR => {
                d.cpus.push(SmbiosCpu {
                    socket: str_at(&strings, u8_at(4)),
                    manufacturer: str_at(&strings, u8_at(7)),
                    // Processor Version (10h) — часто дублирует бренд;
                    // надёжный бренд даёт CPUID (cpuid.rs), это запасное.
                    brand: str_at(&strings, u8_at(0x10)),
                });
            }
            T_MEM_DEVICE => {
                // Size (0Ch): 0xC000h → реальный объём в Extended Size (1Ch, MB).
                let size_word = u16_at(0x0C);
                let size_mb: u64 = if size_word == 0xC000 {
                    u32_at(0x1C) as u64
                } else if size_word == 0 || size_word == 0xFFFF {
                    0
                } else {
                    size_word as u64
                };
                let part = str_at(&strings, u8_at(0x1A)); // Part Number
                let mfr = str_at(&strings, u8_at(0x17)); // Manufacturer
                // Пустые слоты: нет объёма и нет содержательных строк. Часть
                // прошивок (Gigabyte) для пустых слотов ставит строку "Unknown".
                let blank = |s: &str| s.is_empty() || s.eq_ignore_ascii_case("unknown");
                if size_mb == 0 && blank(&part) && blank(&mfr) {
                    off = next_struct(buf, fmt_end);
                    continue;
                }
                let raw_type = u8_at(0x12);
                // Configured Clock Speed (20h, фактическая) важнее
                // rated Speed (15h, из SPD).
                let cfg = u16_at(0x20);
                let rated = u16_at(0x15);
                d.dimms.push(SmbiosDimm {
                    locator: str_at(&strings, u8_at(0x10)),
                    manufacturer: mfr,
                    part_number: part,
                    size_gb: size_mb as f64 / 1024.0,
                    speed_mts: if cfg > 0 { cfg } else { rated } as u32,
                    ddr: mem_type_name(raw_type).to_string(),
                });
            }
            _ => {}
        }
        off = next_struct(buf, fmt_end);
    }
    d
}

/// Переход к следующей структуре: от конца форматированной области
/// пропустить таблицу строк (до двух нулей подряд).
fn next_struct(buf: &[u8], fmt_end: usize) -> usize {
    let mut p = fmt_end;
    while p + 1 < buf.len() {
        if buf[p] == 0 && buf[p + 1] == 0 {
            return p + 2;
        }
        p += 1;
    }
    buf.len()
}

extern "system" {
    #[link_name = "GetSystemFirmwareTable"]
    fn GetSystemFirmwareTable(provider: u32, id: u32, buf: *mut u8, size: u32) -> u32;
}

/// Прочитать таблицу SMBIOS из прошивки. None — прошивка не отдала данные.
///
/// Один вызов с заведомо большим буфером: SMBIOS-таблица редко превышает
/// несколько десятков КБ, 256 КБ с запасом. Схема «сначала NULL-запрос
/// размера» для GetSystemFirmwareTable не гарантирована.
pub fn fetch() -> Option<Vec<u8>> {
    // 'RSMB' как мультсимвольная литерал MSVC: первый символ в старшем байте
    // -> 0x52534D42. from_le_bytes даёт 0x424D5352 и ядро отвечает
    // ERROR_INVALID_FUNCTION - проверено эмпирически на этой машине.
    const RSMB: u32 = u32::from_be_bytes(*b"RSMB");
    const BUF_SIZE: u32 = 256 * 1024;
    unsafe {
        let mut buf = vec![0u8; BUF_SIZE as usize];
        let copied = GetSystemFirmwareTable(RSMB, 0, buf.as_mut_ptr(), BUF_SIZE);
        if copied == 0 || copied > BUF_SIZE {
            return None;
        }
        buf.truncate(copied as usize);
        Some(buf)
    }
}

/// Полный цикл: прочитать и разобрать SMBIOS.
pub fn collect() -> Option<SmbiosData> {
    fetch().map(|b| parse(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Синтетическая структура: type, length (ВКЛЮЧАЕТ заголовок), handle(u16),
    /// данные, строки, 00 00.
    fn struct_buf(typ: u8, data: &[u8], strings: &[&str]) -> Vec<u8> {
        let mut v = vec![typ, (4 + data.len()) as u8];
        v.extend_from_slice(&[0x01, 0x00]); // handle
        v.extend_from_slice(data);
        if strings.is_empty() {
            v.push(0);
            v.push(0); // пустая строковая таблица = двойной NUL
        } else {
            for s in strings {
                v.extend_from_slice(s.as_bytes());
                v.push(0);
            }
            v.push(0); // двойной NUL: терминатор последней строки + ещё один
        }
        v
    }

    #[test]
    fn uuid_mixed_endian() {
        // Нули → "".
        assert_eq!(format_uuid(&[0u8; 16]), "");
        // Простой случай: все байты различимы. Первые три поля — LE,
        // остальные 8 байт — как есть (канонический вид 8-4-4-4-12).
        let b: Vec<u8> = (1..=16).collect();
        assert_eq!(
            format_uuid(&b),
            "04030201-0605-0807-090a-0b0c0d0e0f10"
        );
    }

    #[test]
    fn mem_type_names() {
        // Сверено со спецификацией SMBIOS и kraterjs/smbios-lib.
        assert_eq!(mem_type_name(0x12), "DDR");
        assert_eq!(mem_type_name(0x13), "DDR2");
        assert_eq!(mem_type_name(0x14), "DDR2 FB-DIMM");
        assert_eq!(mem_type_name(0x18), "DDR3");
        assert_eq!(mem_type_name(0x1A), "DDR4");
        assert_eq!(mem_type_name(0x1B), "LPDDR");
        assert_eq!(mem_type_name(0x1E), "LPDDR4");
        assert_eq!(mem_type_name(0x22), "DDR5");
        assert_eq!(mem_type_name(0x23), "LPDDR5");
        assert_eq!(mem_type_name(0x25), "MRDIMM");
        assert_eq!(mem_type_name(0x00), "");
        assert_eq!(mem_type_name(0x26), "");
    }

    #[test]
    fn parse_system_and_bios() {
        let mut buf = Vec::new();
        // Legacy entry point, чтобы проверить structures_start.
        buf.extend_from_slice(b"_SM_");
        buf.extend_from_slice(&[0u8; 12]);
        // Type 0: vendor=1, version=2, segment=0xE000, date=3.
        buf.extend_from_slice(&struct_buf(
            0,
            &[1, 2, 0x00, 0xE0, 3],
            &["AMI", "ALASKA 1.0", "12/01/2023"],
        ));
        // Type 1: manufacturer=1, product=2, version=0, serial=0,
        // UUID=1..16, wake=1, sku=0, family=0.
        buf.extend_from_slice(&struct_buf(
            1,
            &[1, 2, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 1, 0, 0],
            &["ASUS", "ROG STRIX B550"],
        ));
        let d = parse(&buf);
        assert_eq!(d.bios_vendor, "AMI");
        assert_eq!(d.bios_version, "ALASKA 1.0");
        assert_eq!(d.bios_date, "12/01/2023");
        assert_eq!(d.system_manufacturer, "ASUS");
        assert_eq!(d.system_product, "ROG STRIX B550");
        assert_eq!(d.machine_uuid, "04030201-0605-0807-090a-0b0c0d0e0f10");
    }

    #[test]
    fn parse_mem_device_ddr4() {
        // Type 17: form factor=0x09 (DIMM), size=16384 MB, type=0x1A (DDR4),
        // speed=3200, manufacturer idx=1, part idx=2, locator idx=3.
        // Индексы data — от начала форматированной области (Struct[X]=data[X-4]).
        let mut data = vec![0u8; 0x24];
        data[0x0A] = 0x09; // form factor (Struct 0Eh)
        data[0x08..0x0A].copy_from_slice(&16384u16.to_le_bytes()); // Size (Struct 0Ch), 16 ГБ
        data[0x0E] = 0x1A; // Memory Type (Struct 12h), DDR4
        data[0x11..0x13].copy_from_slice(&3200u16.to_le_bytes()); // Speed (Struct 15h)
        data[0x13] = 1; // Manufacturer idx (Struct 17h)
        data[0x16] = 2; // Part Number idx (Struct 1Ah)
        data[0x0C] = 3; // Device Locator idx (Struct 10h)
        let mut buf = struct_buf(17, &data, &["Samsung", "M378A2K43CB2-CKWD", "DIMM 0"]);
        // В struct_buf строки идут в порядке вставки; индексы 1-based:
        // 1=Samsung, 2=M378..., 3=DIMM 0.
        buf.push(127); // end-of-table
        let d = parse(&buf);
        assert_eq!(d.dimms.len(), 1);
        let m = &d.dimms[0];
        assert_eq!(m.manufacturer, "Samsung");
        assert_eq!(m.part_number, "M378A2K43CB2-CKWD");
        assert_eq!(m.locator, "DIMM 0");
        assert!((m.size_gb - 16.0).abs() < 0.01);
        assert_eq!(m.speed_mts, 3200);
        assert_eq!(m.ddr, "DDR4");
    }

    #[test]
    fn parse_mem_device_extended_size() {
        // >64 ГБ: Size=C000h, реальный объём в Extended Size (Struct 1Ch, MB).
        let mut data = vec![0u8; 0x24];
        data[0x08..0x0A].copy_from_slice(&0xC000u16.to_le_bytes());
        data[0x18..0x1C].copy_from_slice(&65536u32.to_le_bytes()); // 64 ГБ
        data[0x0E] = 0x1A; // DDR4
        let buf = struct_buf(17, &data, &[]);
        let d = parse(&buf);
        assert_eq!(d.dimms.len(), 1);
        assert!((d.dimms[0].size_gb - 64.0).abs() < 0.01);
    }

    #[test]
    fn parse_mem_device_empty_slot_skipped() {
        // Пустой слот: size=0, все индексы строк 0.
        let data = vec![0u8; 0x24];
        let buf = struct_buf(17, &data, &[]);
        let d = parse(&buf);
        assert!(d.dimms.is_empty());
    }

    #[test]
    fn parse_mem_device_empty_slot_unknown_strings_skipped() {
        // Пустой слот с прошивки Gigabyte: size=FFFFh, Memory Type=Unknown,
        // а в строковой таблице лежат литеральные "Unknown" — такой слот
        // тоже должен отбрасываться, а не показываться как "Unknown 0 ГБ".
        let mut data = vec![0u8; 0x24];
        data[0x08..0x0A].copy_from_slice(&0xFFFFu16.to_le_bytes()); // Size
        data[0x0E] = 0x02; // Memory Type = Unknown
        data[0x0C] = 1; // Device Locator idx -> "DIMM 0"
        data[0x13] = 3; // Manufacturer idx -> "Unknown"
        data[0x16] = 5; // Part Number idx -> "Unknown"
        let buf = struct_buf(
            17,
            &data,
            &["DIMM 0", "P0 CHANNEL A", "Unknown", "Unknown", "Unknown", "Unknown"],
        );
        let d = parse(&buf);
        assert!(d.dimms.is_empty());
    }

    #[test]
    fn parse_garbage_is_safe() {
        // Случайный мусор не должен паниковать.
        let garbage: Vec<u8> = (0..200u32).map(|i| (i * 37 % 251) as u8).collect();
        let _ = parse(&garbage);
        let _ = parse(&[]);
        let _ = parse(b"_SM32xxxx");
    }

    /// Живая проверка на этой машине: SMBIOS обязана читаться.
    /// Печатает разобранные данные для визуального контроля.
    #[test]
    fn live_smbios() {
        let Some(d) = collect() else {
            eprintln!("SMBIOS недоступен (пропуск живого теста)");
            return;
        };
        eprintln!("BIOS: {} {} от {}", d.bios_vendor, d.bios_version, d.bios_date);
        eprintln!(
            "System: {} {}",
            d.system_manufacturer, d.system_product
        );
        eprintln!("Board: {} {}", d.board_manufacturer, d.board_product);
        eprintln!("UUID: {}", d.machine_uuid);
        for c in &d.cpus {
            eprintln!("CPU: socket={} mfr={} brand={}", c.socket, c.manufacturer, c.brand);
        }
        for m in &d.dimms {
            eprintln!(
                "DIMM: {} {} {} ГБ {} МТ/с {} part={}",
                m.locator, m.manufacturer, m.size_gb, m.speed_mts, m.ddr, m.part_number
            );
        }
        assert!(!d.machine_uuid.is_empty() || !d.system_manufacturer.is_empty());
    }

    /// Отладочный дамп сырых структур (запускать вручную: -- --ignored --nocapture).
    /// Показывает реальные смещения полей на этой машине.
    #[test]
    #[ignore]
    fn dump_raw_structures() {
        let Some(buf) = fetch() else {
            eprintln!("SMBIOS недоступен");
            return;
        };
        if buf.len() > 8 {
            eprintln!(
                "RawSMBIOSData: used20={:02x} major={} minor={} rev={} table_len={}",
                buf[0],
                buf[1],
                buf[2],
                buf[3],
                u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]])
            );
        }
        for (needle, pos) in [
            ("American", buf.windows(8).position(|w| w == *b"American")),
            ("Gigabyte", buf.windows(8).position(|w| w == *b"Gigabyte")),
            ("X570", buf.windows(4).position(|w| w == *b"X570")),
            ("_SM32", buf.windows(5).position(|w| w == *b"_SM32")),
            ("_SM_", buf.windows(4).position(|w| w == *b"_SM_")),
        ] {
            eprintln!("pos {needle}: {pos:?}");
        }
        let mut off = structures_start(&buf);
        eprintln!("start={off} total={}", buf.len());
        let mut shown = 0;
        while off + 4 <= buf.len() && shown < 30 {
            let typ = buf[off];
            let len = buf[off + 1] as usize;
            if typ == 127 {
                eprintln!("--- end-of-table @ {off:#06x} ---");
                break;
            }
            if len < 4 {
                eprintln!("--- BROKEN type {typ} len {len} @ {off:#06x} ---");
                break;
            }
            let fmt_end = off + len;
            if fmt_end + 2 > buf.len() {
                break;
            }
            eprintln!("--- type {typ} len {len} @ {off:#06x} ---");
            let chunk = &buf[off..fmt_end];
            for (i, c) in chunk.chunks(16).enumerate() {
                let hex: Vec<String> = c.iter().map(|b| format!("{b:02x}")).collect();
                let ascii: String = c
                    .iter()
                    .map(|&b| if b.is_ascii_graphic() { b as char } else { '.' })
                    .collect();
                eprintln!("{:04x}: {:<47}  {}", off + i * 16, hex.join(" "), ascii);
            }
            let strings = string_table(&buf, fmt_end);
            // ВНИМАНИЕ: часть прошивок (Gigabyte X570) не ставит двойной NUL в
            // конец строковой таблицы — string_table читает дальше в байты
            // следующих структур, поэтому хвост str[] может быть мусором.
            // Реальные строки всегда на своих индексах (1..n) — это не баг.
            for (i, s) in strings.iter().enumerate() {
                eprintln!("   str[{}] = {s:?}", i + 1);
            }
            off = next_struct(&buf, fmt_end);
            shown += 1;
        }
    }
}