//! Bateria de periféricos Logitech via HID++ 2.0 (mouse/teclado/headset, por receptor USB,
//! Bluetooth ou cabo). Fala direto com a coleção HID++ de cada dispositivo, sem depender do G HUB
//! (que continua podendo rodar em paralelo: cada handle recebe a sua cópia dos relatórios).

use std::{ffi::c_void, mem::size_of};
use windows::{
    core::{GUID, PCWSTR},
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::*,
            HumanInterfaceDevice::*,
        },
        Foundation::*,
        Storage::FileSystem::*,
        System::{Threading::*, IO::*},
    },
};

const LOGITECH_VID: u16 = 0x046D;
const SWID: u8 = 0x0D; // identifica nossas requisições entre o tráfego de outros programas
const LONG_REPORT: u8 = 0x11;

#[derive(Clone, Debug, PartialEq)]
pub struct Battery {
    pub name: String,
    pub kind: Kind,
    /// Última porcentagem lida (continua preenchida depois que o aparelho desliga).
    pub percent: Option<u8>,
    pub charging: bool,
    /// `false` quando o aparelho está desligado ou fora de alcance.
    pub online: bool,
}

/// Releituras rápidas seguidas sem resposta até considerar um aparelho desligado. Mouse e teclado sem fio
/// não avisam que desligaram: simplesmente param de responder. Com a releitura a cada ~2 s, 2 faltas seguidas
/// (cerca de 5 s) separam "desligou" de "só demorou a acordar" sem deixar o vermelho para 1 minuto depois.
const MISS_LIMIT: u32 = 2;

/// Resultado de uma releitura rápida de um aparelho conhecido.
pub struct Probe {
    pub battery: Battery,
    /// `false` = o aparelho nem respondeu ao protocolo (típico de mouse/teclado desligado atrás do receptor).
    pub answered: bool,
}

/// Lembra os aparelhos já vistos para manter a última porcentagem quando eles desligam.
#[derive(Default)]
pub struct Tracker {
    entries: Vec<(Battery, u32)>, // (último estado, releituras seguidas sem resposta)
}

impl Tracker {
    fn find(&mut self, b: &Battery) -> Option<&mut (Battery, u32)> {
        self.entries.iter_mut().find(|(k, _)| k.name == b.name && k.kind == b.kind)
    }

    /// O receptor avisou que o aparelho saiu do ar: desligado na hora, mantendo a última porcentagem.
    pub fn mark_offline(&mut self, name: &str, kind: Kind) {
        if let Some((known, misses)) = self.entries.iter_mut().find(|(k, _)| k.name == name && k.kind == kind) {
            known.online = false;
            known.charging = false;
            *misses = MISS_LIMIT;
        }
    }

    /// Resultado da descoberta completa: só traz aparelhos novos  (os já conhecidos são lidos pela releitura
    /// rápida). Quem não aparece aqui não muda de estado.
    pub fn update(&mut self, found: Vec<Battery>) -> Vec<Battery> {
        for f in found {
            match self.find(&f) {
                Some((known, misses)) => {
                    if f.online {
                        *known = f;
                        *misses = 0;
                    } else {
                        known.online = false;
                        known.charging = false;
                        *misses = MISS_LIMIT;
                    }
                }
                None => {
                    let misses = if f.online { 0 } else { MISS_LIMIT };
                    self.entries.push((f, misses));
                }
            }
        }
        self.entries.iter().map(|(b, _)| b.clone()).collect()
    }

    /// Releitura rápida dos aparelhos conhecidos, a cada poucos segundos:
    /// - respondeu com bateria: atualiza porcentagem e "carregando";
    /// - respondeu sem bateria (headset desligado atrás do dongle): desligado na hora;
    /// - não respondeu: desligado depois de [`MISS_LIMIT`] faltas seguidas.
    /// Em todos os casos desligado mantém a última porcentagem. Aparelho desconhecido é ignorado.
    pub fn refresh(&mut self, probes: Vec<Probe>) -> Vec<Battery> {
        for p in probes {
            let Some((known, misses)) = self.find(&p.battery) else { continue };
            if p.answered && p.battery.online {
                *known = p.battery;
                *misses = 0;
            } else if p.answered {
                known.online = false;
                known.charging = false;
                *misses = MISS_LIMIT;
            } else {
                *misses += 1;
                if *misses >= MISS_LIMIT {
                    known.online = false;
                    known.charging = false;
                }
            }
        }
        self.entries.iter().map(|(b, _)| b.clone()).collect()
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Keyboard,
    Mouse,
    Headset,
    Other,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Keyboard => "KB",
            Kind::Mouse => "Mouse",
            Kind::Headset => "Headset",
            Kind::Other => "Dev",
        }
    }
    fn from_hidpp(t: u8) -> Self {
        match t {
            0 | 2 => Kind::Keyboard,
            3 | 4 | 5 => Kind::Mouse,
            8 | 9 => Kind::Headset,
            _ => Kind::Other,
        }
    }
}

struct Dev {
    h: HANDLE,
    ev: HANDLE,
    in_len: usize,
    out_len: usize,
}

impl Drop for Dev {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.ev);
            let _ = CloseHandle(self.h);
        }
    }
}

fn hid_paths() -> Vec<Vec<u16>> {
    unsafe {
        let guid: GUID = HidD_GetHidGuid();
        let mut len = 0u32;
        if CM_Get_Device_Interface_List_SizeW(&mut len, &guid, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS || len < 2 {
            return vec![];
        }
        let mut buf = vec![0u16; len as usize];
        if CM_Get_Device_Interface_ListW(&guid, PCWSTR::null(), &mut buf, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return vec![];
        }
        buf.split(|&c| c == 0).filter(|s| !s.is_empty()).map(|s| s.iter().copied().chain(Some(0)).collect()).collect()
    }
}

struct Info {
    is_receiver: bool,
}

/// Abre o dispositivo só para consulta (acesso 0) e diz se é uma coleção HID++ longa da Logitech.
fn inspect(path: &[u16]) -> Option<(Info, usize, usize)> {
    unsafe {
        let h = CreateFileW(PCWSTR(path.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None).ok()?;
        let result = (|| {
            let mut attr = HIDD_ATTRIBUTES { Size: size_of::<HIDD_ATTRIBUTES>() as u32, ..Default::default() };
            if !HidD_GetAttributes(h, &mut attr) || attr.VendorID != LOGITECH_VID {
                return None;
            }
            let mut pp = PHIDP_PREPARSED_DATA::default();
            if !HidD_GetPreparsedData(h, &mut pp) {
                return None;
            }
            let mut caps = HIDP_CAPS::default();
            let ok = HidP_GetCaps(pp, &mut caps) == HIDP_STATUS_SUCCESS;
            let _ = HidD_FreePreparsedData(pp);
            #[cfg(debug_assertions)]
            eprintln!(
                "[hid] pid={:04X} page={:04X} usage={:04X} in={} out={} feat={}",
                attr.ProductID, caps.UsagePage, caps.Usage, caps.InputReportByteLength, caps.OutputReportByteLength, caps.FeatureReportByteLength
            );
            if !ok || !(caps.UsagePage == 0xFF00 || caps.UsagePage == 0xFF43) || !matches!(caps.OutputReportByteLength, 7 | 20) {
                return None;
            }
            let mut name = [0u16; 126];
            let _ = HidD_GetProductString(h, name.as_mut_ptr() as *mut c_void, size_of::<[u16; 126]>() as u32);
            let n = String::from_utf16_lossy(&name).trim_end_matches('\0').to_lowercase();
            Some((Info { is_receiver: n.contains("receiver") }, caps.InputReportByteLength as usize, caps.OutputReportByteLength as usize))
        })();
        let _ = CloseHandle(h);
        result
    }
}

fn open(path: &[u16], in_len: usize, out_len: usize) -> Option<Dev> {
    unsafe {
        let h = CreateFileW(
            PCWSTR(path.as_ptr()),
            (GENERIC_READ | GENERIC_WRITE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            None,
        )
        .ok()?;
        let ev = CreateEventW(None, true, false, None).ok()?;
        Some(Dev { h, ev, in_len, out_len })
    }
}

impl Dev {
    fn write(&self, data: &[u8]) -> bool {
        unsafe {
            let mut buf = vec![0u8; self.out_len];
            buf[..data.len().min(self.out_len)].copy_from_slice(&data[..data.len().min(self.out_len)]);
            let _ = ResetEvent(self.ev);
            let mut ov = OVERLAPPED { hEvent: self.ev, ..Default::default() };
            let r = WriteFile(self.h, Some(&buf), None, Some(&mut ov));
            if r.is_err() && GetLastError() != ERROR_IO_PENDING {
                return false;
            }
            let mut n = 0u32;
            WaitForSingleObject(self.ev, 500) == WAIT_OBJECT_0 && GetOverlappedResult(self.h, &ov, &mut n, false).is_ok()
        }
    }

    fn read(&self, ms: u32) -> Option<Vec<u8>> {
        unsafe {
            let mut buf = vec![0u8; self.in_len];
            let _ = ResetEvent(self.ev);
            let mut ov = OVERLAPPED { hEvent: self.ev, ..Default::default() };
            let r = ReadFile(self.h, Some(&mut buf), None, Some(&mut ov));
            if r.is_err() && GetLastError() != ERROR_IO_PENDING {
                return None;
            }
            let mut n = 0u32;
            if WaitForSingleObject(self.ev, ms) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(self.h, Some(&ov));
                let _ = GetOverlappedResult(self.h, &ov, &mut n, true);
                return None;
            }
            GetOverlappedResult(self.h, &ov, &mut n, false).ok()?;
            buf.truncate(n as usize);
            Some(buf)
        }
    }

    /// Descarta relatórios antigos da fila deste handle (respostas a pedidos de outros programas ou a pedidos
    /// nossos que já expiraram). Sem isso, a resposta lida pode ser de um pedido anterior, com dado velho.
    fn drain(&self) {
        for _ in 0..32 {
            if self.read(1).is_none() {
                break;
            }
        }
    }

    /// Chamada HID++ 2.0: devolve os 16 bytes de parâmetros da resposta.
    fn call(&self, idx: u8, feat: u8, func: u8, params: &[u8], timeout_ms: u32) -> Option<Vec<u8>> {
        let mut req = [0u8; 20];
        req[0] = LONG_REPORT;
        req[1] = idx;
        req[2] = feat;
        req[3] = (func << 4) | SWID;
        req[4..4 + params.len()].copy_from_slice(params);
        self.drain();
        if !self.write(&req) {
            return None;
        }
        let t0 = std::time::Instant::now();
        while t0.elapsed().as_millis() < timeout_ms as u128 {
            let left = timeout_ms.saturating_sub(t0.elapsed().as_millis() as u32).max(1);
            let r = self.read(left)?;
            if r.len() < 5 || r[1] != idx {
                #[cfg(debug_assertions)]
                eprintln!("[hid]   ignorado (esperava idx={idx:02X}): {:02X?}", &r[..r.len().min(10)]);
                continue;
            }
            if r[2] == feat && r[3] == req[3] {
                return Some(r[4..].to_vec());
            }
            if (r[2] == 0xFF && r[3] == feat && r[4] == req[3]) || r[2] == 0x8F {
                #[cfg(debug_assertions)]
                eprintln!("[hid]   erro idx={idx:02X} feat={feat:02X} func={func}: {:02X?}", &r[..r.len().min(9)]);
                return None; // erro HID++ (feature inexistente, dispositivo offline...)
            }
        }
        None
    }

    fn feature(&self, idx: u8, id: u16, timeout_ms: u32) -> Option<u8> {
        let r = self.call(idx, 0x00, 0, &id.to_be_bytes(), timeout_ms)?;
        (r[0] != 0).then_some(r[0])
    }

    fn name_and_kind(&self, idx: u8) -> (String, Kind) {
        let Some(f) = self.feature(idx, 0x0005, 500) else { return ("Logitech".into(), Kind::Other) };
        let kind = self.call(idx, f, 2, &[], 500).map_or(Kind::Other, |r| Kind::from_hidpp(r[0]));
        let count = self.call(idx, f, 0, &[], 500).map_or(0, |r| r[0] as usize);
        let mut name = Vec::new();
        while name.len() < count {
            let Some(r) = self.call(idx, f, 1, &[name.len() as u8], 500) else { break };
            let take = (count - name.len()).min(16);
            name.extend_from_slice(&r[..take]);
        }
        let name = String::from_utf8_lossy(&name).trim_matches('\0').trim().to_string();
        (if name.is_empty() { "Logitech".into() } else { name }, kind)
    }

    fn battery(&self, idx: u8) -> Option<(u8, bool)> {
        if let Some(f) = self.feature(idx, 0x1004, 500) {
            let r = self.call(idx, f, 1, &[], 500)?; // GetStatus: % , nível, estado
            return Some((r[0].min(100), matches!(r[2], 1..=3)));
        }
        if let Some(f) = self.feature(idx, 0x1000, 500) {
            let r = self.call(idx, f, 0, &[], 500)?; // GetBatteryLevelStatus
            return Some((r[0].min(100), matches!(r[2], 1..=4)));
        }
        if let Some(f) = self.feature(idx, 0x1001, 500) {
            let r = self.call(idx, f, 0, &[], 500)?; // tensão em mV + flags
            let mv = u16::from_be_bytes([r[0], r[1]]);
            return Some((voltage_to_percent(mv), r[2] & 0x80 != 0));
        }
        if let Some(f) = self.feature(idx, 0x1F20, 500) {
            // ADC Measurement (ex.: G733): a função 0 devolve a tensão em mV (2 bytes) + flags.
            // Medido no G733: sem fio = [0F C9 01 ...] (4041 mV); com o cabo = [.. .. 03 ...] com a tensão
            // subindo ~10 mV a cada 10 s. Logo o bit 0x02 é "carregando"; o 0x01 tem outro significado.
            // A função 1 devolve outra coisa e não serve.
            let r = self.call(idx, f, 0, &[], 500)?;
            let mv = u16::from_be_bytes([r[0], r[1]]);
            #[cfg(debug_assertions)]
            eprintln!("[hid]   ADC: {mv} mV, flags={:02X}", r[2]);
            return Some((adc_voltage_to_percent(mv), r[2] & 0x02 != 0));
        }
        None
    }
}

/// Curva de descarga típica de Li-Po de 1 célula (mV → %).
fn voltage_to_percent(mv: u16) -> u8 {
    const T: [(u16, u8); 13] = [
        (4186, 100), (4067, 90), (3989, 80), (3922, 70), (3859, 60), (3811, 50), (3778, 40),
        (3751, 30), (3717, 20), (3671, 10), (3646, 5), (3579, 2), (3500, 0),
    ];
    if mv >= T[0].0 {
        return 100;
    }
    for w in T.windows(2) {
        let ((hi_v, hi_p), (lo_v, lo_p)) = (w[0], w[1]);
        if mv >= lo_v {
            let f = (mv - lo_v) as f32 / (hi_v - lo_v) as f32;
            return (lo_p as f32 + f * (hi_p - lo_p) as f32).round() as u8;
        }
    }
    0
}

/// Diagnóstico (`--adc`): lê a tensão/flags do headset (recurso 0x1F20) uma vez por segundo,
/// para ver o que muda ao conectar ou desconectar o cabo de carga.
#[cfg(debug_assertions)]
pub fn debug_watch_adc(seconds: u32) {
    for path in hid_paths() {
        let Some((info, in_len, out_len)) = inspect(&path) else { continue };
        if info.is_receiver || out_len != 20 {
            continue;
        }
        let Some(dev) = open(&path, in_len, out_len) else { continue };
        let Some(f) = dev.feature(0xFF, 0x1F20, 500) else { continue };
        println!("lendo o ADC do headset por {seconds} s (conecte/desconecte o cabo agora)...");
        let t0 = std::time::Instant::now();
        let mut last = (0u16, 0u8);
        for i in 0..seconds {
            match dev.call(0xFF, f, 0, &[], 800) {
                Some(r) => {
                    let (mv, fl) = (u16::from_be_bytes([r[0], r[1]]), r[2]);
                    let mark = if (mv, fl) != last { "  <-- mudou" } else { "" };
                    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
                    println!("t={:>3}s ms={ms} {mv} mV  flags={fl:02X}  raw={:02X?}{mark}", t0.elapsed().as_secs(), &r[..6]);
                    last = (mv, fl);
                }
                None => println!("t={:>3}s  sem resposta", t0.elapsed().as_secs()),
            }
            if i + 1 < seconds {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        }
        return;
    }
    println!("headset não encontrado");
}

/// Diagnóstico (`--listen`): escuta, sem enviar nada, tudo o que as coleções HID++ publicam por conta própria
/// (avisos de ligar/desligar, bateria, etc.), com a hora de cada relatório.
#[cfg(debug_assertions)]
pub fn debug_listen(seconds: u32) {
    let mut devs: Vec<(String, Dev)> = Vec::new();
    for path in hid_paths() {
        let Some((info, in_len, out_len)) = inspect(&path) else { continue };
        let Some(dev) = open(&path, in_len, out_len) else { continue };
        let label = format!("{}{}", if info.is_receiver { "receptor" } else { "direto" }, if out_len == 7 { "/curto" } else { "/longo" });
        devs.push((label, dev));
    }
    println!("escutando {} coleção(ões) por {seconds} s (ligue/desligue o mouse agora)...", devs.len());
    let t0 = std::time::Instant::now();
    while t0.elapsed().as_secs() < seconds as u64 {
        for (label, dev) in &devs {
            if let Some(r) = dev.read(40) {
                let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
                println!("t={:>5.1}s ms={ms} {label:<15} {:02X?}", t0.elapsed().as_secs_f32(), &r[..r.len().min(12)]);
            }
        }
    }
    println!("fim");
}
/// Diagnóstico: lê registradores HID++ 1.0 do receptor pela coleção de relatórios curtos.
#[cfg(debug_assertions)]
fn debug_receiver_short(dev: &Dev) {
    let reg = |sub: u8, r: u8, p: [u8; 3]| {
        if !dev.write(&[0x10, 0xFF, sub, r, p[0], p[1], p[2]]) {
            eprintln!("[rx] write falhou reg {r:02X}");
            return;
        }
        let t0 = std::time::Instant::now();
        while t0.elapsed().as_millis() < 600 {
            match dev.read(300) {
                Some(b) => {
                    eprintln!("[rx] reg {r:02X}{p:02X?} -> {:02X?}", b);
                    if b.len() >= 4 && (b[2] == sub || b[2] == 0x8F) {
                        break;
                    }
                }
                None => break,
            }
        }
    };
    reg(0x81, 0x02, [0, 0, 0]); // estado de conexão
    for n in 0..6u8 {
        reg(0x83, 0xB5, [0x20 + n, 0, 0]); // info de pareamento do slot n+1
    }
}

/// Curva do G733 (recurso 0x1F20, que informa só a tensão): pontos (mV, %) em ordem decrescente.
///
/// Os pontos são os da calibração da família G633/G733 usada pelo projeto HeadsetControl
/// (https://github.com/Sapd/HeadsetControl). Conferi contra o G HUB num G733 real, sem fio:
/// 4041 mV = 91 % (curva: 92 %) e 4060 mV = 95 % (curva: 95 %). Com o cabo conectado o carregador
/// empurra a tensão para cima, então o valor durante a carga tende a ficar acima do real.
fn adc_voltage_to_percent(mv: u16) -> u8 {
    const T: [(u16, u8); 8] =
        [(4100, 100), (3950, 80), (3850, 60), (3750, 40), (3650, 20), (3500, 10), (3300, 5), (3150, 0)];
    if mv >= T[0].0 {
        return 100;
    }
    for w in T.windows(2) {
        let ((hi_v, hi_p), (lo_v, lo_p)) = (w[0], w[1]);
        if mv >= lo_v {
            let f = (mv - lo_v) as f32 / (hi_v - lo_v) as f32;
            return (lo_p as f32 + f * (hi_p - lo_p) as f32).round() as u8;
        }
    }
    0
}

/// Onde um aparelho foi encontrado, para relê-lo depois sem refazer a descoberta.
#[derive(Clone)]
pub struct Target {
    path: Vec<u16>,
    in_len: usize,
    out_len: usize,
    idx: u8,
    is_receiver: bool,
    name: String,
    kind: Kind,
}

impl Target {
    /// Nome e tipo, para casar com a lista de aparelhos.
    pub fn id(&self) -> (&str, Kind) {
        (&self.name, self.kind)
    }

    /// `true` se este aparelho fica atrás de um receptor, na posição `idx`.
    pub fn is_on_receiver_slot(&self, idx: u8) -> bool {
        self.is_receiver && self.idx == idx
    }
}

/// Aviso do receptor: o aparelho da posição `idx` ligou (`connected`) ou desligou/saiu do alcance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkEvent {
    pub idx: u8,
    pub connected: bool,
}

/// Interpreta um relatório curto do receptor (HID++ 1.0, sub-id 0x41 "device connection"). O bit 0x40 do
/// primeiro dado indica "sem link". Medido com o mouse PRO X2: `10 01 41 11 62` ao desligar e `10 01 41 11 A2` ao ligar.
fn link_event(r: &[u8]) -> Option<LinkEvent> {
    (r.len() >= 5 && r[0] == 0x10 && r[2] == 0x41 && (1..=6).contains(&r[1]))
        .then(|| LinkEvent { idx: r[1], connected: r[4] & 0x40 == 0 })
}

/// Escuta os avisos de ligar/desligar dos receptores, numa thread própria, e os envia por `tx`.
/// Isso torna instantâneo o que a releitura periódica só perceberia em alguns segundos. Se o receptor
/// for desconectado e reconectado, a escuta recomeça sozinha.
pub fn watch_receivers(tx: std::sync::mpsc::Sender<LinkEvent>) {
    std::thread::spawn(move || loop {
        let mut devs: Vec<Dev> = Vec::new();
        for path in hid_paths() {
            if let Some((info, in_len, out_len)) = inspect(&path) {
                if info.is_receiver && out_len == 7 {
                    if let Some(d) = open(&path, in_len, out_len) {
                        devs.push(d);
                    }
                }
            }
        }
        if devs.is_empty() {
            std::thread::sleep(std::time::Duration::from_secs(5));
            continue;
        }
        let mut quick_errors = 0;
        loop {
            let mut any = false;
            for d in &devs {
                let t0 = std::time::Instant::now();
                match d.read(250) {
                    Some(r) => {
                        any = true;
                        quick_errors = 0;
                        if let Some(ev) = link_event(&r) {
                            if tx.send(ev).is_err() {
                                return; // o app encerrou
                            }
                        }
                    }
                    // Falha imediata (e não tempo esgotado): receptor removido.
                    None if t0.elapsed() < std::time::Duration::from_millis(100) => quick_errors += 1,
                    None => quick_errors = 0,
                }
            }
            if !any && quick_errors > 0 {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            if quick_errors >= 10 {
                break; // reabre as coleções
            }
        }
    });
}
/// Resultado da descoberta completa.
pub struct Scan {
    /// Aparelhos encontrados agora (os já conhecidos não são relidos aqui).
    pub batteries: Vec<Battery>,
    /// Todos os aparelhos conhecidos: os de antes (mesmo que estejam desligados) mais os novos.
    pub targets: Vec<Target>,
}

/// Descoberta completa (lenta: testa todas as posições dos receptores). Só as baterias, para o `--probe`.
pub fn scan() -> Vec<Battery> {
    scan_full(&[]).batteries
}

/// Releitura rápida dos aparelhos conhecidos (poucas dezenas de ms quando respondem): a porcentagem e o
/// "carregando" aparecem logo, e um aparelho que parou de responder é percebido em poucos segundos.
pub fn scan_quick(targets: &[Target]) -> Vec<Probe> {
    let mut out = Vec::new();
    for t in targets {
        let silent = Probe {
            battery: Battery { name: t.name.clone(), kind: t.kind, percent: None, charging: false, online: false },
            answered: false,
        };
        let Some(dev) = open(&t.path, t.in_len, t.out_len) else {
            out.push(silent);
            continue;
        };
        let ping_ms = if t.is_receiver { 700 } else { 250 };
        if dev.call(t.idx, 0x00, 1, &[0, 0, 0x5A], ping_ms).is_none() {
            out.push(silent);
            continue;
        }
        out.push(Probe {
            battery: match dev.battery(t.idx) {
                Some((percent, charging)) => {
                    Battery { name: t.name.clone(), kind: t.kind, percent: Some(percent), charging, online: true }
                }
                None => Battery { name: t.name.clone(), kind: t.kind, percent: None, charging: false, online: false },
            },
            answered: true,
        });
    }
    out
}

/// Varre os dispositivos Logitech HID++. Os aparelhos em `known` não são testados de novo (a releitura
/// rápida cuida deles) e continuam na lista mesmo desligados; só as posições ainda desconhecidas são
/// testadas, com tempo curto, para um mouse ou teclado ligado depois ser achado logo. A primeira varredura
/// (`known` vazio) espera mais, porque um aparelho em repouso demora a acordar.
pub fn scan_full(known: &[Target]) -> Scan {
    let first = known.is_empty();
    let mut out: Vec<Battery> = Vec::new();
    let mut targets: Vec<Target> = Vec::new();
    for path in hid_paths() {
        let Some((info, in_len, out_len)) = inspect(&path) else { continue };
        let Some(dev) = open(&path, in_len, out_len) else { continue };
        if out_len == 7 {
            #[cfg(debug_assertions)]
            debug_receiver_short(&dev);
            continue; // coleção de relatórios curtos: só diagnóstico
        }
        let indices: &[u8] = if info.is_receiver { &[1, 2, 3, 4, 5, 6] } else { &[0xFF, 0x00] };
        for &idx in indices {
            if let Some(k) = known.iter().find(|k| k.path == path && k.idx == idx) {
                targets.push(k.clone());
                continue;
            }
            // Ping (IRoot.getProtocolVersion): só segue se houver dispositivo respondendo.
            let ping_ms = match (info.is_receiver, first) {
                (true, true) => 1200,
                (true, false) => 400,
                (false, _) => 250,
            };
            if dev.call(idx, 0x00, 1, &[0, 0, 0x5A], ping_ms).is_none() {
                #[cfg(debug_assertions)]
                eprintln!("[hid] idx {idx:02X}: sem resposta");
                continue;
            }
            #[cfg(debug_assertions)]
            eprintln!("[hid] idx {idx:02X}: respondeu");
            #[cfg(debug_assertions)]
            if let Some(fs) = dev.feature(idx, 0x0001, 500) {
                let n = dev.call(idx, fs, 0, &[], 500).map_or(0, |r| r[0]);
                let mut ids = Vec::new();
                for i in 1..=n {
                    if let Some(r) = dev.call(idx, fs, 1, &[i], 500) {
                        ids.push(format!("{:02X}:{:04X}", i, u16::from_be_bytes([r[0], r[1]])));
                    }
                }
                eprintln!("[hid]   features idx={idx:02X}: {}", ids.join(" "));
            }
            let (name, kind) = dev.name_and_kind(idx);
            #[cfg(debug_assertions)]
            eprintln!("[hid]   nome={name:?} tipo={kind:?}");
            targets.push(Target {
                path: path.clone(),
                in_len,
                out_len,
                idx,
                is_receiver: info.is_receiver,
                name: name.clone(),
                kind,
            });
            let b = match dev.battery(idx) {
                Some((percent, charging)) => Battery { name, kind, percent: Some(percent), charging, online: true },
                // O dispositivo responde ao protocolo mas não informa bateria: está desligado.
                None => Battery { name, kind, percent: None, charging: false, online: false },
            };
            match out.iter_mut().find(|o| o.name == b.name && o.kind == b.kind) {
                Some(existing) => {
                    if b.online && !existing.online {
                        *existing = b;
                    }
                }
                None => out.push(b),
            }
        }
    }
    Scan { batteries: out, targets }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn bat(name: &str, pct: Option<u8>, charging: bool, online: bool) -> Battery {
        Battery { name: name.into(), kind: Kind::Mouse, percent: pct, charging, online }
    }

    fn probe(name: &str, pct: Option<u8>, charging: bool, online: bool, answered: bool) -> Probe {
        Probe { battery: bat(name, pct, charging, online), answered }
    }

    #[test]
    fn mouse_that_stops_answering_goes_off_after_two_quick_misses_keeping_percent() {
        let mut t = Tracker::default();
        t.update(vec![bat("M", Some(73), false, true)]);

        // 1ª falta: ainda online (pode só estar acordando).
        let out = t.refresh(vec![probe("M", None, false, false, false)]);
        assert!(out[0].online && out[0].percent == Some(73));

        // 2ª seguida: desligado, mantém a última porcentagem.
        let out = t.refresh(vec![probe("M", None, false, false, false)]);
        assert!(!out[0].online && out[0].percent == Some(73));
    }

    #[test]
    fn a_single_silent_probe_between_answers_does_not_turn_it_red() {
        let mut t = Tracker::default();
        t.update(vec![bat("M", Some(73), false, true)]);
        t.refresh(vec![probe("M", None, false, false, false)]);
        t.refresh(vec![probe("M", Some(73), false, true, true)]); // respondeu: zera as faltas
        let out = t.refresh(vec![probe("M", None, false, false, false)]);
        assert!(out[0].online);
    }

    #[test]
    fn device_comes_back_online_with_fresh_reading_on_the_next_probe() {
        let mut t = Tracker::default();
        t.update(vec![bat("M", Some(73), false, true)]);
        t.refresh(vec![probe("M", None, false, false, false)]);
        t.refresh(vec![probe("M", None, false, false, false)]);
        let out = t.refresh(vec![probe("M", Some(70), false, true, true)]);
        assert!(out[0].online && out[0].percent == Some(70));
    }

    #[test]
    fn answering_without_battery_means_off_immediately_and_keeps_percent() {
        let mut t = Tracker::default();
        t.update(vec![bat("H", Some(87), true, true)]);
        let out = t.refresh(vec![probe("H", None, false, false, true)]);
        assert!(!out[0].online);
        assert!(!out[0].charging); // desligado não está carregando
        assert_eq!(out[0].percent, Some(87));
    }

    #[test]
    fn device_first_seen_offline_has_no_percent() {
        let mut t = Tracker::default();
        let out = t.update(vec![bat("H", None, false, false)]);
        assert!(!out[0].online && out[0].percent.is_none());
    }

    #[test]
    fn full_scan_only_adds_new_devices_and_never_turns_known_ones_off() {
        let mut t = Tracker::default();
        t.update(vec![bat("A", Some(50), false, true)]);
        // Uma descoberta que não traz o "A" (ele já é lido pela releitura rápida) não o desliga.
        let out = t.update(vec![bat("B", Some(20), false, true)]);
        assert!(out.iter().find(|b| b.name == "A").unwrap().online);
        assert!(out.iter().find(|b| b.name == "B").unwrap().online);
    }

    #[test]
    fn devices_are_tracked_independently() {
        let mut t = Tracker::default();
        t.update(vec![bat("A", Some(50), false, true), bat("B", Some(20), false, true)]);
        for _ in 0..2 {
            t.refresh(vec![probe("A", Some(49), false, true, true), probe("B", None, false, false, false)]);
        }
        let out = t.refresh(vec![]);
        assert!(out.iter().find(|b| b.name == "A").unwrap().online);
        let b = out.iter().find(|b| b.name == "B").unwrap();
        assert!(!b.online && b.percent == Some(20));
    }

    #[test]
    fn quick_refresh_shows_charging_fast() {
        let mut t = Tracker::default();
        t.update(vec![bat("H", Some(90), false, true)]);
        // O cabo foi conectado: aparece como carregando na hora.
        let out = t.refresh(vec![probe("H", Some(91), true, true, true)]);
        assert!(out[0].charging && out[0].online && out[0].percent == Some(91));
        // Respondeu mas sem bateria: desligado, mantém a última porcentagem.
        let out = t.refresh(vec![probe("H", None, false, false, true)]);
        assert!(!out[0].online && !out[0].charging && out[0].percent == Some(91));
    }

    #[test]
    fn quick_refresh_ignores_unknown_devices() {
        let mut t = Tracker::default();
        assert!(t.refresh(vec![probe("X", Some(50), false, true, true)]).is_empty());
    }
    #[test]
    fn receiver_connection_notices_are_decoded_from_real_captures() {
        // Capturas reais do receptor com o mouse PRO X2 SUPERSTRIKE.
        assert_eq!(link_event(&[0x10, 0x01, 0x41, 0x11, 0x62, 0x00, 0x00]), Some(LinkEvent { idx: 1, connected: false }));
        assert_eq!(link_event(&[0x10, 0x01, 0x41, 0x11, 0xA2, 0x00, 0x00]), Some(LinkEvent { idx: 1, connected: true }));
        // Erro HID++ 1.0 e relatório longo não são avisos de conexão.
        assert_eq!(link_event(&[0x10, 0x02, 0x8F, 0x00, 0x1D, 0x08, 0x00]), None);
        assert_eq!(link_event(&[0x11, 0x01, 0x00, 0x1D, 0x04, 0x02, 0x5A]), None);
        assert_eq!(link_event(&[0x10]), None);
    }

    #[test]
    fn receiver_disconnect_notice_turns_device_off_immediately_keeping_percent() {
        let mut t = Tracker::default();
        t.update(vec![bat("M", Some(73), false, true)]);
        t.mark_offline("M", Kind::Mouse);
        let out = t.refresh(vec![]);
        assert!(!out[0].online && out[0].percent == Some(73));
        // Ao ligar de novo, a primeira leitura que responde o recoloca no ar.
        let out = t.refresh(vec![probe("M", Some(72), false, true, true)]);
        assert!(out[0].online && out[0].percent == Some(72));
    }
    #[test]
    fn g733_curve_matches_g_hub_readings() {
        // Leituras reais do G HUB com o G733 sem fio.
        assert!((91..=93).contains(&adc_voltage_to_percent(4041)));
        assert!((94..=96).contains(&adc_voltage_to_percent(4060)));
        assert_eq!(adc_voltage_to_percent(4100), 100);
        assert_eq!(adc_voltage_to_percent(4300), 100);
        assert_eq!(adc_voltage_to_percent(3150), 0);
        assert_eq!(adc_voltage_to_percent(3000), 0);
    }

    #[test]
    fn g733_curve_is_monotonic() {
        let mut last = 0;
        for mv in (3000..=4300).step_by(5) {
            let p = adc_voltage_to_percent(mv);
            assert!(p >= last, "queda em {mv} mV");
            last = p;
        }
    }

    #[test]
    fn voltage_curve_is_monotonic() {
        let mut last = 0;
        for mv in (3400..=4300).step_by(10) {
            let p = voltage_to_percent(mv);
            assert!(p >= last, "queda em {mv} mV");
            last = p;
        }
        assert_eq!(voltage_to_percent(3300), 0);
        assert_eq!(voltage_to_percent(4300), 100);
    }
}