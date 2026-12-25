//! CPUID-идентификация CPU (IdentificationLayer HAL, v1.7).
//!
//! Единственный авторитетный источник family/model/stepping и числа
//! логических процессоров — сам процессор через CPUID, а не строки
//! прошивки (SMBIOS Type 4 на части плат режет бренд, напр. "Ryzen 7 5800"
//! вместо "5800X"). Работает без админ-прав и без драйверов.
//!
//! Читаем только leaf 0 (макс. leaf), leaf 1 (family/model/stepping,
//! логические процессоры, AES-NI) и leaf 7 subleaf 0 (AVX2). Кэши
//! (leaf 4/0x8000001D) не читаем — на части AMD-плоскостей они врут,
//! а для модели мощности не нужны.

use wattledger_core::model::IdentInfo;

/// Раскодированные идентификаторы CPU из leaf 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuIds {
    /// Семейство с учётом extended family (0xF + ext при base 0xF).
    pub family: u32,
    /// Модель с учётом extended model (base + ext<<4 при base 6/0xF).
    pub model: u32,
    pub stepping: u32,
    /// Логических процессоров из EBX[23:16]; 0 — не сообщено.
    pub logical: u32,
}

/// Чистый раскод leaf 1 (без интринсиков — тестируемо на любой машине).
pub fn decode(eax: u32, ebx: u32) -> CpuIds {
    let stepping = eax & 0xF;
    let base_model = (eax >> 4) & 0xF;
    let base_family = (eax >> 8) & 0xF;
    let ext_model = (eax >> 16) & 0xF;
    let ext_family = (eax >> 20) & 0xFF;
    let family = if base_family == 0xF {
        base_family + ext_family
    } else {
        base_family
    };
    let model = if base_family == 0x6 || base_family == 0xF {
        base_model + (ext_model << 4)
    } else {
        base_model
    };
    CpuIds {
        family,
        model,
        stepping,
        logical: (ebx >> 16) & 0xFF,
    }
}

/// Заполняет CPUID-поля IdentInfo. На не-x86 и при eax < 1 — no-op
/// (cpuid остаётся false).
pub fn fill_ident(ident: &mut IdentInfo) {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::{__cpuid, __cpuid_count};
        let leaf0 = __cpuid(0);
        if leaf0.eax < 1 {
            return;
        }
        let l1 = __cpuid(1);
        let ids = decode(l1.eax, l1.ebx);
        ident.cpu_family = ids.family;
        ident.cpu_model = ids.model;
        ident.cpu_stepping = ids.stepping;
        // Число логических CPU берём из ОС (available_parallelism): CPUID
        // leaf 1 EBX[23:16] на гибридных Intel (Alder/Raptor Lake) недостоверен
        // — вместо числа потоков отдаёт «макс. адресируемые ID» (≥64/128;
        // libstats#289, OpCore-Simplify#754). CPUID — только fallback.
        let os_logical = std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(0);
        ident.cpu_logical = if os_logical > 0 { os_logical } else { ids.logical };
        ident.aes = l1.ecx & (1 << 25) != 0;
        if leaf0.eax >= 7 {
            let l7 = __cpuid_count(7, 0);
            ident.avx2 = l7.ebx & (1 << 5) != 0;
        }
        ident.cpuid = true;
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = ident;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_zen3() {
        // Ryzen 7 5800X: family 25 (0xF + 0xA), model 33 (1 + 2<<4), stepping 0.
        // leaf1.EAX = 0x0A20F10, EBX[23:16] = 16 потоков.
        let ids = decode(0x0A20F10, 16 << 16);
        assert_eq!(
            ids,
            CpuIds {
                family: 25,
                model: 33,
                stepping: 0,
                logical: 16
            }
        );
    }

    #[test]
    fn decode_coffeelake() {
        // Core i7-8700K: family 6, model 158 (0xE + 9<<4), stepping 0xA.
        let ids = decode(0x906EA, 12 << 16);
        assert_eq!(
            ids,
            CpuIds {
                family: 6,
                model: 158,
                stepping: 10,
                logical: 12
            }
        );
    }

    #[test]
    fn decode_legacy_base_family() {
        // Family 15 (Pentium 4 без ext family), model 3, stepping 2.
        let ids = decode((0xF << 8) | (3 << 4) | 2, 0);
        assert_eq!(ids.family, 15);
        assert_eq!(ids.model, 3);
        assert_eq!(ids.stepping, 2);
        assert_eq!(ids.logical, 0);
    }

    #[test]
    fn decode_ext_family_only() {
        // base family 0xF + ext 1 → 16 (P4 HT / Athlon 64 X5+).
        let ids = decode((1 << 20) | (0xF << 8), 0);
        assert_eq!(ids.family, 16);
    }

    /// Диагностический дамп реального CPUID (запуск: --ignored --nocapture).
    #[test]
    #[ignore]
    fn dump_cpuid_live() {
        let mut ident = IdentInfo::default();
        fill_ident(&mut ident);
        println!(
            "CPUID live: cpuid={} family={} model={} stepping={} logical={} aes={} avx2={}",
            ident.cpuid,
            ident.cpu_family,
            ident.cpu_model,
            ident.cpu_stepping,
            ident.cpu_logical,
            ident.aes,
            ident.avx2
        );
        assert!(ident.cpuid, "на x86_64 CPUID обязан прочитаться");
        assert!(ident.cpu_logical >= 1);
    }

    /// v1.9.1: cpu_logical обязан совпадать с числом потоков, видимым ОС
    /// (на гибридных Intel CPUID EBX[23:16] завышено — не берём его).
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn fill_ident_logical_matches_os() {
        let mut ident = IdentInfo::default();
        fill_ident(&mut ident);
        let os = std::thread::available_parallelism().unwrap().get() as u32;
        assert_eq!(
            ident.cpu_logical, os,
            "cpu_logical должен равняться available_parallelism()"
        );
    }
}