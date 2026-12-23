//! Bateria de aparelhos de qualquer marca, sem protocolo próprio do fabricante.
//!
//! Duas fontes padronizadas:
//! 1. **Propriedade de bateria do Windows**: aparelhos Bluetooth (mouse, teclado, fone) que informam a
//!    bateria ao sistema. É a mesma porcentagem que o Windows mostra em Configurações > Bluetooth.
//!    A chave da propriedade não está documentada no SDK, mas é a usada pelos monitores de bateria Bluetooth.
//! 2. **Página HID "Battery System" (0x85)**: qualquer aparelho USB/HID que declare o nível de carga
//!    (uso 0x64 relativo ou 0x65 absoluto) é lido pelo relatório padrão, sem conhecer a marca.
//!
//! Aparelhos com receptor próprio (Razer, Corsair, Delux…) só aparecem aqui se declararem uma dessas duas formas.

use crate::hidpp::{self, Battery, Kind};
use std::{ffi::c_void, mem::size_of};
use windows::{
    core::{GUID, PCWSTR},
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::*,
            DeviceQuery::*,
            HumanInterfaceDevice::*,
            Properties::*,
        },
        Foundation::*,
        Storage::FileSystem::*,
    },
};

const LOGITECH_VID: u16 = 0x046D; // já lido pelo HID++ (mais completo): não duplicar
const PAGE_BATTERY_SYSTEM: u16 = 0x0085;
const USAGE_RELATIVE_SOC: u16 = 0x0064;
const USAGE_ABSOLUTE_SOC: u16 = 0x0065;
const USAGE_CHARGING: u16 = 0x0044;

/// Faltas seguidas (uma leitura a cada ~30 s) até marcar um aparelho como desligado.
const MISS_LIMIT: u32 = 2;

/// Tipo do aparelho a partir do nome (é só o ícone: o que importa é a porcentagem).
pub fn classify(name: &str) -> Kind {
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if has(&["mouse", "mice", "rato"]) {
        Kind::Mouse
    } else if has(&["keyboard", "teclado", "keypad"]) {
        Kind::Keyboard
    } else if has(&["headset", "headphone", "fone", "earbud", "earphone", "buds", "airpods", "audio"]) {
        Kind::Headset
    } else {
        Kind::Other
    }
}

/// Converte o valor bruto do relatório para porcentagem usando o intervalo lógico declarado pelo aparelho.
/// Valor fora do intervalo (ou intervalo vazio) = leitura inválida.
pub fn percent_from_raw(raw: u32, min: i32, max: i32) -> Option<u8> {
    if max <= min {
        return None;
    }
    let (v, min, max) = (i64::from(raw), i64::from(min), i64::from(max));
    if v < min || v > max {
        return None;
    }
    Some((((v - min) * 100 + (max - min) / 2) / (max - min)) as u8)
}

/// Lembra os aparelhos lidos por estas fontes: se um deixar de responder, continua na lista com a última
/// porcentagem, marcado como desligado (vermelho na barra), como acontece com os Logitech.
#[derive(Default)]
pub struct GenericTracker {
    known: Vec<(Battery, u32)>, // (último estado, leituras seguidas sem aparecer)
}

impl GenericTracker {
    pub fn update(&mut self, found: Vec<Battery>) -> Vec<Battery> {
        let same = |a: &Battery, b: &Battery| a.name == b.name && a.kind == b.kind;
        for (k, misses) in &mut self.known {
            if !found.iter().any(|f| same(f, k)) {
                *misses += 1;
                if *misses >= MISS_LIMIT {
                    k.online = false;
                    k.charging = false;
                }
            }
        }
        for f in found {
            match self.known.iter_mut().find(|(k, _)| same(k, &f)) {
                Some((k, misses)) => {
                    *k = f;
                    *misses = 0;
                }
                None => self.known.push((f, 0)),
            }
        }
        self.known.iter().map(|(b, _)| b.clone()).collect()
    }
}

/// Tira das leituras genéricas o que os aparelhos já lidos pelo HID++ (Logitech) cobrem, para não aparecer
/// duas vezes (por exemplo o mesmo fone pelo Bluetooth e pelo receptor).
pub fn not_already_listed(existing: &[Battery], generic: &[Battery]) -> Vec<Battery> {
    generic
        .iter()
        .filter(|g| {
            let gn = g.name.to_lowercase();
            !existing.iter().any(|e| {
                let en = e.name.to_lowercase();
                en.len() >= 3 && gn.len() >= 3 && (gn.contains(&en) || en.contains(&gn))
            })
        })
        .cloned()
        .collect()
}

fn dedupe(mut v: Vec<Battery>) -> Vec<Battery> {
    let mut seen: Vec<(String, Kind)> = Vec::new();
    v.retain(|b| {
        let key = (b.name.clone(), b.kind);
        if seen.contains(&key) {
            false
        } else {
            seen.push(key);
            true
        }
    });
    v
}

/// Tudo o que as duas fontes padronizadas informam agora.
pub fn read_all() -> Vec<Battery> {
    let mut v = read_hid();
    v.extend(read_windows());
    dedupe(v)
}

/// `false` se o Windows sabe que o aparelho está desconectado. Um Bluetooth pareado continua na lista de dispositivos,
/// com a última bateria, mesmo desligado. `container` é o identificador do aparelho inteiro (ele aparece como vários
/// dispositivos).
unsafe fn is_connected(container: GUID) -> bool {
    let id: Vec<u16> = format!("{{{container:?}}}").encode_utf16().chain(Some(0)).collect();
    let wanted = [DEVPROPCOMPKEY { Key: DEVPKEY_DeviceContainer_IsConnected, Store: DEVPROP_STORE_SYSTEM, LocaleName: PCWSTR::null() }];
    let (mut count, mut props) = (0u32, std::ptr::null_mut());
    if DevGetObjectProperties(DevObjectTypeDeviceContainer, PCWSTR(id.as_ptr()), 0, &wanted, &mut count, &mut props).is_err() || props.is_null() {
        return true;
    }
    let found = std::slice::from_raw_parts(props, count as usize);
    let disconnected = found.iter().any(|p| p.Type == DEVPROP_TYPE_BOOLEAN && p.BufferSize >= 1 && *(p.Buffer as *const u8) == 0);
    DevFreeObjectProperties(found);
    !disconnected
}

/// Aparelhos para os quais o Windows conhece a bateria (Bluetooth e outros).
pub fn read_windows() -> Vec<Battery> {
    let battery = DEVPROPKEY { fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5), pid: 2 };
    let friendly = DEVPROPKEY { fmtid: GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0), pid: 14 };
    let desc = DEVPROPKEY { fmtid: GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0), pid: 2 };
    let mut out = Vec::new();
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(None, PCWSTR::null(), None, DIGCF_ALLCLASSES | DIGCF_PRESENT) else {
            return out;
        };
        let text = |d: &SP_DEVINFO_DATA, key: &DEVPROPKEY| -> String {
            let mut ty = DEVPROPTYPE::default();
            let mut buf = [0u8; 512];
            if SetupDiGetDevicePropertyW(set, d, key, &mut ty, Some(&mut buf), None, 0).is_err() {
                return String::new();
            }
            let w: Vec<u16> = buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
            String::from_utf16_lossy(&w).trim().to_string()
        };
        let mut i = 0u32;
        loop {
            let mut d = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(set, i, &mut d).is_err() {
                break;
            }
            i += 1;
            let mut ty = DEVPROPTYPE::default();
            let mut b = [0u8; 4];
            if SetupDiGetDevicePropertyW(set, &d, &battery, &mut ty, Some(&mut b), None, 0).is_err() || b[0] > 100 {
                continue;
            }
            let mut id = [0u8; 16];
            let has_container = SetupDiGetDevicePropertyW(set, &d, &DEVPKEY_Device_ContainerId, &mut ty, Some(&mut id), None, 0).is_ok();
            if has_container && !is_connected(std::mem::transmute::<[u8; 16], GUID>(id)) {
                continue;
            }
            let mut name = text(&d, &friendly);
            if name.is_empty() {
                name = text(&d, &desc);
            }
            if name.is_empty() {
                continue;
            }
            out.push(Battery { kind: classify(&name), name, percent: Some(b[0]), charging: false, online: true });
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    out
}

struct Cand {
    kind: HIDP_REPORT_TYPE,
    report_id: u8,
    link: u16,
    usage: u16,
    min: i32,
    max: i32,
}

/// Campos de nível de carga (página 0x85, uso 0x64/0x65) declarados em relatórios de entrada ou feature.
unsafe fn battery_candidates(pp: PHIDP_PREPARSED_DATA, caps: &HIDP_CAPS) -> Vec<Cand> {
    let mut out = Vec::new();
    for (kind, count) in [(HidP_Input, caps.NumberInputValueCaps), (HidP_Feature, caps.NumberFeatureValueCaps)] {
        let mut n = count;
        if n == 0 {
            continue;
        }
        let mut v: Vec<HIDP_VALUE_CAPS> = vec![std::mem::zeroed(); n as usize];
        if HidP_GetValueCaps(kind, v.as_mut_ptr(), &mut n, pp) != HIDP_STATUS_SUCCESS {
            continue;
        }
        for c in &v[..n as usize] {
            if c.UsagePage != PAGE_BATTERY_SYSTEM {
                continue;
            }
            let usage = if c.IsRange { c.Anonymous.Range.UsageMin } else { c.Anonymous.NotRange.Usage };
            if usage == USAGE_RELATIVE_SOC || usage == USAGE_ABSOLUTE_SOC {
                out.push(Cand { kind, report_id: c.ReportID, link: c.LinkCollection, usage, min: c.LogicalMin, max: c.LogicalMax });
            }
        }
    }
    out
}

/// Lê o relatório (só leitura) e devolve (porcentagem, carregando).
unsafe fn read_candidate(h: HANDLE, path: &[u16], pp: PHIDP_PREPARSED_DATA, caps: &HIDP_CAPS, c: &Cand) -> Option<(u8, bool)> {
    let is_feature = c.kind == HidP_Feature;
    let len = if is_feature { caps.FeatureReportByteLength } else { caps.InputReportByteLength } as usize;
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u8; len];
    buf[0] = c.report_id;
    let ok = if is_feature {
        HidD_GetFeature(h, buf.as_mut_ptr() as *mut c_void, len as u32)
    } else {
        // Relatório de entrada exige abrir para leitura (teclado e mouse do sistema recusam: então é ignorado).
        let r = CreateFileW(PCWSTR(path.as_ptr()), GENERIC_READ.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None).ok()?;
        let ok = HidD_GetInputReport(r, buf.as_mut_ptr() as *mut c_void, len as u32);
        let _ = CloseHandle(r);
        ok
    };
    if !ok {
        return None;
    }
    let mut raw = 0u32;
    if HidP_GetUsageValue(c.kind, PAGE_BATTERY_SYSTEM, Some(c.link), c.usage, &mut raw, pp, &buf) != HIDP_STATUS_SUCCESS {
        return None;
    }
    let pct = percent_from_raw(raw, c.min, c.max)?;
    let mut usages = [0u16; 16];
    let mut n = usages.len() as u32;
    let charging = HidP_GetUsages(c.kind, PAGE_BATTERY_SYSTEM, Some(c.link), usages.as_mut_ptr(), &mut n, pp, &mut buf) == HIDP_STATUS_SUCCESS
        && usages[..(n as usize).min(usages.len())].contains(&USAGE_CHARGING);
    Some((pct, charging))
}

/// Aparelhos HID (de qualquer marca, exceto Logitech) que declaram o nível de carga no padrão da página 0x85.
pub fn read_hid() -> Vec<Battery> {
    let mut out = Vec::new();
    for p in hidpp::hid_paths() {
        unsafe {
            let Ok(h) = CreateFileW(PCWSTR(p.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None) else {
                continue;
            };
            let mut attr = HIDD_ATTRIBUTES { Size: size_of::<HIDD_ATTRIBUTES>() as u32, ..Default::default() };
            if HidD_GetAttributes(h, &mut attr) && attr.VendorID != LOGITECH_VID {
                let mut pp = PHIDP_PREPARSED_DATA::default();
                if HidD_GetPreparsedData(h, &mut pp) {
                    let mut caps = HIDP_CAPS::default();
                    if HidP_GetCaps(pp, &mut caps) == HIDP_STATUS_SUCCESS {
                        let cands = battery_candidates(pp, &caps);
                        if !cands.is_empty() {
                            let mut b = [0u16; 126];
                            let _ = HidD_GetProductString(h, b.as_mut_ptr() as *mut c_void, size_of::<[u16; 126]>() as u32);
                            let mut name = String::from_utf16_lossy(&b).trim_end_matches('\0').trim().to_string();
                            if name.is_empty() {
                                name = "Aparelho HID".into();
                            }
                            let kind = match (caps.UsagePage, caps.Usage) {
                                (1, 2) => Kind::Mouse,
                                (1, 6) => Kind::Keyboard,
                                _ => classify(&name),
                            };
                            for c in &cands {
                                if let Some((pct, charging)) = read_candidate(h, &p, pp, &caps, c) {
                                    out.push(Battery { name: name.clone(), kind, percent: Some(pct), charging, online: true });
                                    break;
                                }
                            }
                        }
                    }
                    let _ = HidD_FreePreparsedData(pp);
                }
            }
            let _ = CloseHandle(h);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bat(name: &str, kind: Kind, pct: u8) -> Battery {
        Battery { name: name.into(), kind, percent: Some(pct), charging: false, online: true }
    }

    #[test]
    fn percent_scales_by_the_declared_range() {
        assert_eq!(percent_from_raw(50, 0, 100), Some(50));
        assert_eq!(percent_from_raw(255, 0, 255), Some(100));
        assert_eq!(percent_from_raw(128, 0, 255), Some(50));
        assert_eq!(percent_from_raw(5, 1, 5), Some(100));
        assert_eq!(percent_from_raw(0, 0, 100), Some(0));
    }

    #[test]
    fn percent_rejects_invalid_readings() {
        assert_eq!(percent_from_raw(101, 0, 100), None); // fora do intervalo
        assert_eq!(percent_from_raw(50, 100, 100), None); // intervalo vazio
        assert_eq!(percent_from_raw(50, 100, 0), None); // intervalo invertido
    }

    #[test]
    fn classify_by_name() {
        assert_eq!(classify("Razer DeathAdder V3 Wireless Mouse"), Kind::Mouse);
        assert_eq!(classify("Teclado sem fio"), Kind::Keyboard);
        assert_eq!(classify("G435 Wireless Gaming Headset"), Kind::Headset);
        assert_eq!(classify("Galaxy Buds2"), Kind::Headset);
        assert_eq!(classify("Controle sem fio"), Kind::Other);
    }

    #[test]
    fn tracker_keeps_last_percent_after_two_misses() {
        let mut t = GenericTracker::default();
        let first = t.update(vec![bat("Mouse BT", Kind::Mouse, 80)]);
        assert!(first[0].online);
        let one_miss = t.update(vec![]);
        assert!(one_miss[0].online, "uma falta não deve apagar o aparelho");
        let two_misses = t.update(vec![]);
        assert!(!two_misses[0].online);
        assert_eq!(two_misses[0].percent, Some(80));
        let back = t.update(vec![bat("Mouse BT", Kind::Mouse, 78)]);
        assert!(back[0].online);
        assert_eq!(back[0].percent, Some(78));
    }

    #[test]
    fn tracker_does_not_duplicate_devices() {
        let mut t = GenericTracker::default();
        t.update(vec![bat("A", Kind::Mouse, 10), bat("B", Kind::Headset, 20)]);
        let v = t.update(vec![bat("A", Kind::Mouse, 11), bat("B", Kind::Headset, 21)]);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].percent, Some(11));
    }

    #[test]
    fn skips_devices_already_read_by_hidpp() {
        let existing = [bat("G733 Gaming Headset", Kind::Headset, 90)];
        let generic = [bat("G733", Kind::Headset, 90), bat("Galaxy Buds2", Kind::Headset, 60)];
        let kept = not_already_listed(&existing, &generic);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].name, "Galaxy Buds2");
    }

    #[test]
    fn dedupe_removes_repeated_name_and_kind() {
        let v = dedupe(vec![bat("X", Kind::Mouse, 1), bat("X", Kind::Mouse, 1), bat("X", Kind::Other, 1)]);
        assert_eq!(v.len(), 2);
    }
}
