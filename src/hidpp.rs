//! Bateria de periféricos Logitech via HID++ 2.0 (mouse/teclado/headset, por receptor USB,
//! Bluetooth ou cabo). Fala direto com a coleção HID++ de cada dispositivo, sem depender do G HUB
//! (que continua podendo rodar em paralelo: cada handle recebe a sua cópia dos relatórios).

use crate::ghub;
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

impl Probe {
    /// Quanto esta resposta vale quando o mesmo aparelho foi lido em dois lugares.
    fn rank(&self) -> u8 {
        u8::from(self.answered) + u8::from(self.answered && self.battery.online)
    }
}

/// Lembra os aparelhos já vistos para manter a última porcentagem quando eles desligam.
#[derive(Default)]
pub struct Tracker {
    entries: Vec<(Battery, u32)>, // (último estado, releituras seguidas sem resposta)
}

/// Guarda a leitura nova. Alguns aparelhos não informam a porcentagem enquanto carregam: nesse caso fica a última.
fn absorb(known: &mut Battery, new: Battery) {
    let last = known.percent;
    *known = new;
    known.percent = known.percent.or(last);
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

    /// O receptor ou o cabo foi tirado do PC: nenhuma releitura alcança mais o aparelho, então ele é marcado como
    /// desligado aqui (senão ficaria "ligado" para sempre).
    pub fn mark_missing(&mut self, targets: &[Target]) {
        for (known, misses) in &mut self.entries {
            if !targets.iter().any(|t| t.name == known.name && t.kind == known.kind) {
                known.online = false;
                known.charging = false;
                *misses = MISS_LIMIT;
            }
        }
    }

    /// Resultado da descoberta completa: só traz aparelhos (ou lugares) novos; os já conhecidos são lidos pela
    /// releitura rápida, e é ela que decide quando um deles desligou.
    pub fn update(&mut self, found: Vec<Battery>) -> Vec<Battery> {
        for f in found {
            match self.find(&f) {
                Some((known, misses)) => {
                    if f.online {
                        absorb(known, f);
                        *misses = 0;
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
    ///
    /// O mesmo aparelho pode vir em dois lugares (um mouse no cabo também ocupa a posição dele no receptor): vale a
    /// melhor resposta, e o silêncio nos dois conta como uma falta só.
    pub fn refresh(&mut self, probes: Vec<Probe>) -> Vec<Battery> {
        for (known, misses) in &mut self.entries {
            let same = probes.iter().filter(|p| p.battery.name == known.name && p.battery.kind == known.kind);
            let Some(p) = same.max_by_key(|p| p.rank()) else { continue };
            if p.answered && p.battery.online {
                absorb(known, p.battery.clone());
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

pub(crate) fn hid_paths() -> Vec<Vec<u16>> {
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
    pid: u16,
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
            Some((Info { is_receiver: n.contains("receiver"), pid: attr.ProductID }, caps.InputReportByteLength as usize, caps.OutputReportByteLength as usize))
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
        let Ok(ev) = CreateEventW(None, true, false, None) else {
            let _ = CloseHandle(h);
            return None;
        };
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
            if WaitForSingleObject(self.ev, 500) != WAIT_OBJECT_0 {
                // Cancela e espera o cancelamento: o Windows ainda pode escrever em `ov` e ler `buf`, que
                // deixam de existir quando esta função termina.
                let _ = CancelIoEx(self.h, Some(&ov));
                let _ = GetOverlappedResult(self.h, &ov, &mut n, true);
                return false;
            }
            GetOverlappedResult(self.h, &ov, &mut n, false).is_ok()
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

    /// Pedido HID++ 2.0 e a resposta dele.
    fn ask(&self, idx: u8, feat: u8, func: u8, params: &[u8], timeout_ms: u32) -> Reply {
        let mut req = [0u8; 20];
        req[0] = LONG_REPORT;
        req[1] = idx;
        req[2] = feat;
        req[3] = (func << 4) | SWID;
        req[4..4 + params.len()].copy_from_slice(params);
        self.drain();
        if !self.write(&req) {
            return Reply::Silent;
        }
        let t0 = std::time::Instant::now();
        loop {
            let left = timeout_ms.saturating_sub(t0.elapsed().as_millis() as u32);
            if left == 0 {
                return Reply::Silent;
            }
            let Some(r) = self.read(left) else { return Reply::Silent };
            if let Some(reply) = match_reply(&req, &r) {
                #[cfg(debug_assertions)]
                if !matches!(reply, Reply::Ok(_)) {
                    eprintln!("[hid]   erro idx={idx:02X} feat={feat:02X} func={func}: {:02X?}", &r[..r.len().min(9)]);
                }
                return reply;
            }
        }
    }

    /// Como [`Dev::ask`], para quando só interessa a resposta: devolve os parâmetros (16 bytes ou mais).
    fn call(&self, idx: u8, feat: u8, func: u8, params: &[u8], timeout_ms: u32) -> Option<Vec<u8>> {
        if let Reply::Ok(p) = self.ask(idx, feat, func, params, timeout_ms) { Some(p) } else { None }
    }

    /// Posição do recurso `id` na tabela do aparelho. `Ok(None)` = ele não tem esse recurso; `Err` = não deu para
    /// saber agora.
    fn feature_index(&self, idx: u8, id: u16, timeout_ms: u32) -> Result<Option<u8>, NoAnswer> {
        match self.ask(idx, 0x00, 0, &id.to_be_bytes(), timeout_ms) {
            Reply::Ok(p) => Ok((p[0] != 0).then_some(p[0])),
            Reply::Refused(_) | Reply::Silent => Err(NoAnswer),
        }
    }

    #[cfg(debug_assertions)]
    fn feature(&self, idx: u8, id: u16, timeout_ms: u32) -> Option<u8> {
        self.feature_index(idx, id, timeout_ms).ok().flatten()
    }

    /// Nome e tipo. `None` = o aparelho parou de responder no meio: melhor tentar de novo depois do que guardar um
    /// nome pela metade e mostrar o ícone errado até o app ser reaberto.
    fn name_and_kind(&self, idx: u8) -> Option<(String, Kind)> {
        let Some(f) = self.feature_index(idx, 0x0005, 500).ok()? else { return Some(("Logitech".into(), Kind::Other)) };
        let kind = Kind::from_hidpp(self.call(idx, f, 2, &[], 500)?[0]);
        let count = self.call(idx, f, 0, &[], 500)?[0] as usize;
        let mut name = Vec::new();
        while name.len() < count {
            let r = self.call(idx, f, 1, &[name.len() as u8], 500)?;
            let take = (count - name.len()).min(16);
            name.extend_from_slice(&r[..take]);
        }
        let name = String::from_utf8_lossy(&name).trim_matches('\0').trim().to_string();
        Some((if name.is_empty() { "Logitech".into() } else { name }, kind))
    }

    /// Lê a bateria pelo recurso `gauge`. A posição do recurso é confirmada a cada leitura (custa pouco), para nunca
    /// chamar a função errada se outro aparelho for pareado na mesma posição do receptor.
    fn read_gauge(&self, idx: u8, gauge: Gauge, first_ms: u32) -> Reading {
        let feat = match self.ask(idx, 0x00, 0, &gauge.feature_id().to_be_bytes(), first_ms) {
            Reply::Ok(p) if p[0] == 0 => return Reading::Silent, // há outro aparelho nesta posição
            Reply::Ok(p) => p[0],
            failed => return failed.as_reading(),
        };
        match self.ask(idx, feat, gauge.function(), &[], 500) {
            Reply::Ok(p) => gauge.decode(&p),
            failed => failed.as_reading(),
        }
    }
}

/// O aparelho não respondeu, ou não pôde informar o que foi pedido.
#[derive(Debug, PartialEq)]
struct NoAnswer;

/// Erro HID++ 2.0 "ocupado": o aparelho está ligado, só não pôde responder agora.
const ERR_BUSY: u8 = 0x08;

/// Resposta a um pedido HID++.
#[derive(Debug, PartialEq)]
enum Reply {
    /// Parâmetros da resposta: sempre 16 bytes ou mais (uma resposta mais curta é completada com zeros).
    Ok(Vec<u8>),
    /// O próprio aparelho recusou o pedido, com este código de erro.
    Refused(u8),
    /// Ninguém respondeu a tempo, ou o receptor avisou que o aparelho não está ao alcance.
    Silent,
}

impl Reply {
    /// O que um pedido de bateria sem resposta útil diz sobre o aparelho.
    fn as_reading(&self) -> Reading {
        match self {
            Reply::Refused(code) if *code != ERR_BUSY => Reading::Off,
            _ => Reading::Silent,
        }
    }
}

/// Casa um relatório recebido com o pedido enviado. `None` = é tráfego de outro programa ou um aviso avulso.
fn match_reply(req: &[u8; 20], r: &[u8]) -> Option<Reply> {
    if r.len() < 5 || r[1] != req[1] {
        return None;
    }
    if r[2] == req[2] && r[3] == req[3] {
        let mut params = r[4..].to_vec();
        if params.len() < 16 {
            params.resize(16, 0);
        }
        return Some(Reply::Ok(params));
    }
    // Erro: repete a posição do recurso e a função do pedido que falhou.
    if r[3] != req[2] || r[4] != req[3] {
        return None;
    }
    match r[2] {
        0xFF => Some(Reply::Refused(r.get(5).copied().unwrap_or(0))),
        0x8F => Some(Reply::Silent), // HID++ 1.0: o receptor não alcança o aparelho
        _ => None,
    }
}

/// Recurso HID++ por onde o aparelho informa a bateria.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Gauge {
    /// 0x1004: porcentagem pronta.
    Unified,
    /// 0x1000: porcentagem pronta.
    Level,
    /// 0x1001: só a tensão (alguns mouses e teclados LIGHTSPEED).
    Voltage,
    /// 0x1F20 "ADC Measurement": só a tensão (ex.: G733).
    Adc,
}

/// Uma leitura da bateria.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Reading {
    On { level: Level, charging: bool },
    /// Respondeu que a leitura está indisponível: headset desligado atrás do dongle.
    Off,
    /// Não respondeu: dormindo, desligado ou só perdeu o pedido.
    Silent,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Level {
    Percent(u8),
    Millivolts(u16),
    /// Ligado, mas sem informar o nível agora.
    Unknown,
}

impl Gauge {
    const ALL: [Gauge; 4] = [Gauge::Unified, Gauge::Level, Gauge::Voltage, Gauge::Adc];

    fn feature_id(self) -> u16 {
        match self {
            Gauge::Unified => 0x1004,
            Gauge::Level => 0x1000,
            Gauge::Voltage => 0x1001,
            Gauge::Adc => 0x1F20,
        }
    }

    /// Função de leitura do recurso (nenhuma delas altera o aparelho).
    fn function(self) -> u8 {
        if self == Gauge::Unified { 1 } else { 0 }
    }

    /// Descobre por qual recurso o aparelho informa a bateria. `Ok(None)` = por nenhum: é um aparelho com fio.
    fn find(mut index_of: impl FnMut(u16) -> Result<Option<u8>, NoAnswer>) -> Result<Option<Gauge>, NoAnswer> {
        for g in Gauge::ALL {
            if index_of(g.feature_id())?.is_some() {
                return Ok(Some(g));
            }
        }
        Ok(None)
    }

    /// Interpreta os parâmetros da resposta (`p` tem pelo menos 16 bytes).
    fn decode(self, p: &[u8]) -> Reading {
        let mv = u16::from_be_bytes([p[0], p[1]]);
        if mv == 0 && matches!(self, Gauge::Voltage | Gauge::Adc) {
            return Reading::Silent; // sem medição: nenhuma bateria ligada está em 0 V
        }
        let (level, charging) = match self {
            // GetStatus: %, nível aproximado, estado da carga. Quem não mede a porcentagem manda 0 e só o nível.
            Gauge::Unified => {
                let percent = match (p[0], p[1]) {
                    (0, 8) => 90,
                    (0, 4) => 50,
                    (0, 2) => 20,
                    (0, 1) => 5,
                    (n, _) => n.min(100),
                };
                (Level::Percent(percent), matches!(p[2], 1..=3))
            }
            // GetBatteryLevelStatus: %, próximo nível, estado. 0 % quer dizer "não sei" (comum durante a carga);
            // o estado 3 é "carga completa".
            Gauge::Level => {
                let level = match (p[0], p[2]) {
                    (0, 3) => Level::Percent(100),
                    (0, _) => Level::Unknown,
                    (n, _) => Level::Percent(n.min(100)),
                };
                (level, matches!(p[2], 1..=4))
            }
            // Tensão e estado: bit 0x80 = no carregador; com ele, os 3 bits baixos em 1 = carga completa.
            Gauge::Voltage if p[2] & 0x87 == 0x81 => (Level::Percent(100), true),
            Gauge::Voltage => (Level::Millivolts(mv), p[2] & 0x80 != 0),
            // Medido no G733: sem fio = [0F C9 01 ...] (4041 mV); com o cabo = [.. .. 03 ...], com a tensão subindo.
            // Logo o bit 0x02 é "carregando"; o 0x01 tem outro significado.
            Gauge::Adc => (Level::Millivolts(mv), p[2] & 0x02 != 0),
        };
        Reading::On { level, charging }
    }

    /// Estimativa pela tensão, para quando o G HUB não está aberto. No cabo a tensão sobe, e a curva de descarga daria
    /// uma porcentagem alta demais; a de carga só foi medida no headset (0x1F20). Nos outros é `None`: enquanto
    /// carregam, fica a última porcentagem lida fora do cabo.
    fn percent_from_voltage(self, mv: u16, charging: bool) -> Option<u8> {
        match (self, charging) {
            (Gauge::Adc, true) => Some(charging_voltage_to_percent(mv)),
            (Gauge::Adc, false) => Some(adc_voltage_to_percent(mv)),
            (_, true) => None,
            (_, false) => Some(voltage_to_percent(mv)),
        }
    }
}

/// Interpola numa curva `(mV, %)` em ordem decrescente; fora dela, fica no extremo.
fn interpolate(curve: &[(u16, u8)], mv: u16) -> u8 {
    if mv >= curve[0].0 {
        return curve[0].1;
    }
    for w in curve.windows(2) {
        let ((hi_v, hi_p), (lo_v, lo_p)) = (w[0], w[1]);
        if mv >= lo_v {
            let f = (mv - lo_v) as f32 / (hi_v - lo_v) as f32;
            return (lo_p as f32 + f * (hi_p - lo_p) as f32).round() as u8;
        }
    }
    curve[curve.len() - 1].1
}

/// Curva de descarga típica de Li-Po de 1 célula (mV → %).
fn voltage_to_percent(mv: u16) -> u8 {
    const T: [(u16, u8); 13] = [
        (4186, 100), (4067, 90), (3989, 80), (3922, 70), (3859, 60), (3811, 50), (3778, 40),
        (3751, 30), (3717, 20), (3671, 10), (3646, 5), (3579, 2), (3500, 0),
    ];
    interpolate(&T, mv)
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

/// O que identifica o receptor no caminho HID. As coleções dele (relatórios curtos e longos) só diferem no número da
/// coleção: `...&mi_02&col01#7&1f72715b&0&0000#...` e `...&mi_02&col02#7&1f72715b&0&0001#...`.
fn receiver_key(path: &[u16]) -> String {
    let s = String::from_utf16_lossy(path).to_lowercase();
    let mut parts = s.split('#').skip(1);
    let (hardware, instance) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let hardware = hardware.rsplit_once("&col").map_or(hardware, |(a, _)| a);
    let instance = instance.rsplit_once('&').map_or(instance, |(a, _)| a);
    format!("{hardware}#{instance}")
}

/// Posições em que o receptor diz não haver aparelho pareado, para não esperar resposta de quem não existe (1,2 s
/// cada na primeira varredura). É só consulta ao registro de pareamento dele, sem falar com nenhum aparelho.
fn empty_slots(short: &Dev) -> Vec<u8> {
    const WAIT_MS: u32 = 60; // a recusa chega em poucos ms
    let refused = |idx: u8| {
        short.drain();
        if !short.write(&[0x10, 0xFF, 0x83, 0xB5, 0x20 + idx - 1, 0, 0]) {
            return false;
        }
        let t0 = std::time::Instant::now();
        while t0.elapsed().as_millis() < u128::from(WAIT_MS) {
            match short.read(WAIT_MS) {
                Some(r) if is_empty_slot_reply(&r) => return true,
                Some(_) => {}
                None => break, // posição ocupada: a resposta vem num relatório longo, por outra coleção
            }
        }
        false
    };
    trusted_empty_slots((1..=6).filter(|&i| refused(i)).collect())
}

/// Recusa do receptor (HID++ 1.0) ao pedido de informações de pareamento de uma posição vazia.
fn is_empty_slot_reply(r: &[u8]) -> bool {
    r.starts_with(&[0x10, 0xFF, 0x8F, 0x83, 0xB5])
}

/// Se o receptor recusou todas as posições, ele não usa este registro (ex.: Logi Bolt): nenhuma é dada como vazia.
fn trusted_empty_slots(refused: Vec<u8>) -> Vec<u8> {
    if refused.len() == 6 { Vec::new() } else { refused }
}

/// Curva do G733 (recurso 0x1F20, que informa só a tensão): pontos (mV, %) em ordem decrescente.
///
/// Os pontos são os da calibração da família G633/G733 usada pelo projeto HeadsetControl
/// (https://github.com/Sapd/HeadsetControl). Conferi contra o G HUB num G733 real, sem fio:
/// 4041 mV = 91 % (curva: 92 %) e 4060 mV = 95 % (curva: 95 %). Não vale com o cabo conectado: veja
/// [`charging_voltage_to_percent`].
fn adc_voltage_to_percent(mv: u16) -> u8 {
    const T: [(u16, u8); 8] =
        [(4100, 100), (3950, 80), (3850, 60), (3750, 40), (3650, 20), (3500, 10), (3300, 5), (3150, 0)];
    interpolate(&T, mv)
}

/// Curva durante a carga: o carregador empurra a tensão uns 0,35 V para cima, e a curva de descarga mostraria 100 % com
/// a bateria pela metade.
///
/// De 49 % para cima são pontos medidos num G733 no cabo, lado a lado com o G HUB (dezembro de 2026). Perto do fim a
/// tensão quase não muda: 1 mV vale até 6 %, e a estimativa é menos precisa. Abaixo de 49 % não foi medido: é a curva de
/// descarga com a mesma diferença de tensão vista nos 49 %.
fn charging_voltage_to_percent(mv: u16) -> u8 {
    const T: [(u16, u8); 19] = [
        (4200, 100), (4191, 99), (4188, 95), (4187, 93), (4186, 87), (4184, 81), (4182, 74), (4181, 68), (4180, 63),
        (4177, 61), (4173, 59), (4168, 57), (4160, 54), (4149, 49),
        (4104, 40), (4004, 20), (3854, 10), (3654, 5), (3504, 0),
    ];
    interpolate(&T, mv)
}

/// Onde um aparelho foi encontrado, para relê-lo depois sem refazer a descoberta.
#[derive(Clone)]
pub struct Target {
    path: Vec<u16>,
    in_len: usize,
    out_len: usize,
    idx: u8,
    is_receiver: bool,
    pid: u16,
    name: String,
    kind: Kind,
    /// Como ele informa a bateria. `None` = aparelho com fio: é lembrado só para não ser testado de novo.
    gauge: Option<Gauge>,
}

/// `true` se algum aparelho só informa a tensão da bateria (é quando a porcentagem do G HUB ajuda).
pub fn any_voltage_only(targets: &[Target]) -> bool {
    targets.iter().any(|t| matches!(t.gauge, Some(Gauge::Voltage | Gauge::Adc)))
}

impl Target {
    /// Transforma uma leitura no estado que o app mostra. Para quem só informa a tensão, vale a porcentagem do
    /// G HUB, se ele estiver aberto; senão, a estimativa pela curva.
    fn probe(&self, gauge: Gauge, reading: Reading, ghub: &[ghub::Device]) -> Probe {
        let battery = |percent, charging, online| Battery { name: self.name.clone(), kind: self.kind, percent, charging, online };
        match reading {
            Reading::On { level, charging } => {
                let percent = match level {
                    Level::Percent(p) => Some(p),
                    Level::Unknown => None,
                    Level::Millivolts(mv) => {
                        let pid = (!self.is_receiver).then_some(self.pid);
                        ghub::percent_for(ghub, pid, self.kind).or_else(|| gauge.percent_from_voltage(mv, charging))
                    }
                };
                Probe { battery: battery(percent, charging, true), answered: true }
            }
            Reading::Off => Probe { battery: battery(None, false, false), answered: true },
            Reading::Silent => Probe { battery: battery(None, false, false), answered: false },
        }
    }

    /// Espera pela primeira resposta: atrás de um receptor o aparelho pode estar acordando.
    fn first_ms(&self) -> u32 {
        if self.is_receiver { 700 } else { 250 }
    }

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

/// Descoberta completa (lenta: testa todas as posições dos receptores), para o `--probe` e o diagnóstico: as
/// baterias e, à parte, os aparelhos que só informam a tensão (os que aproveitam a porcentagem do G HUB).
pub fn scan(ghub: &[ghub::Device]) -> (Vec<Battery>, bool) {
    let s = scan_full(&[], ghub);
    let voltage_only = any_voltage_only(&s.targets);
    (s.batteries, voltage_only)
}

/// Resume os relatórios de uma interface HID: para entrada, saída e feature, o tamanho e cada
/// (id do relatório : página/uso). Mostra se o aparelho tem um canal próprio do fabricante (bateria, configuração).
unsafe fn report_summary(pp: PHIDP_PREPARSED_DATA, caps: &HIDP_CAPS) -> String {
    let mut out = Vec::new();
    for (label, kind, len, nb, nv) in [
        ("entrada", HidP_Input, caps.InputReportByteLength, caps.NumberInputButtonCaps, caps.NumberInputValueCaps),
        ("saída", HidP_Output, caps.OutputReportByteLength, caps.NumberOutputButtonCaps, caps.NumberOutputValueCaps),
        ("feature", HidP_Feature, caps.FeatureReportByteLength, caps.NumberFeatureButtonCaps, caps.NumberFeatureValueCaps),
    ] {
        if len == 0 {
            continue;
        }
        let mut items: Vec<String> = Vec::new();
        let mut n = nb;
        if n > 0 {
            let mut v: Vec<HIDP_BUTTON_CAPS> = vec![std::mem::zeroed(); n as usize];
            if HidP_GetButtonCaps(kind, v.as_mut_ptr(), &mut n, pp) == HIDP_STATUS_SUCCESS {
                for c in &v[..n as usize] {
                    let usage = if c.IsRange { c.Anonymous.Range.UsageMin } else { c.Anonymous.NotRange.Usage };
                    items.push(format!("id{}:{:04X}/{:04X}", c.ReportID, c.UsagePage, usage));
                }
            }
        }
        let mut n = nv;
        if n > 0 {
            let mut v: Vec<HIDP_VALUE_CAPS> = vec![std::mem::zeroed(); n as usize];
            if HidP_GetValueCaps(kind, v.as_mut_ptr(), &mut n, pp) == HIDP_STATUS_SUCCESS {
                for c in &v[..n as usize] {
                    let usage = if c.IsRange { c.Anonymous.Range.UsageMin } else { c.Anonymous.NotRange.Usage };
                    items.push(format!("id{}:{:04X}/{:04X}", c.ReportID, c.UsagePage, usage));
                }
            }
        }
        items.dedup();
        out.push(format!("{label} {len}B [{}]", items.join(" ")));
    }
    out.join("; ")
}

/// Texto de diagnóstico: todas as interfaces HID do PC (qualquer marca) e o resultado da leitura Logitech.
/// Só abre cada uma para consulta (sem ler dados de teclas ou do mouse) e não inclui números de série.
pub fn diagnose_text() -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    let paths = hid_paths();
    let mut rows: Vec<String> = Vec::new();
    for p in &paths {
        unsafe {
            let Ok(h) = CreateFileW(PCWSTR(p.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None) else {
                continue;
            };
            let mut attr = HIDD_ATTRIBUTES { Size: size_of::<HIDD_ATTRIBUTES>() as u32, ..Default::default() };
            if HidD_GetAttributes(h, &mut attr) {
                let text = |f: unsafe fn(HANDLE, *mut c_void, u32) -> bool| {
                    let mut b = [0u16; 126];
                    let _ = f(h, b.as_mut_ptr() as *mut c_void, size_of::<[u16; 126]>() as u32);
                    String::from_utf16_lossy(&b).trim_end_matches('\0').trim().to_string()
                };
                let product = text(HidD_GetProductString);
                let maker = text(HidD_GetManufacturerString);
                let (mut page, mut usage) = (0u16, 0u16);
                let mut reports = String::new();
                let mut pp = PHIDP_PREPARSED_DATA::default();
                if HidD_GetPreparsedData(h, &mut pp) {
                    let mut caps = HIDP_CAPS::default();
                    if HidP_GetCaps(pp, &mut caps) == HIDP_STATUS_SUCCESS {
                        page = caps.UsagePage;
                        usage = caps.Usage;
                        reports = report_summary(pp, &caps);
                    }
                    let _ = HidD_FreePreparsedData(pp);
                }
                rows.push(format!(
                    "  VID {:04X}  PID {:04X}  página {:04X}  uso {:04X}  {:?}  fabricante {:?}  | {}",
                    attr.VendorID, attr.ProductID, page, usage, product, maker, reports
                ));
            }
            let _ = CloseHandle(h);
        }
    }
    rows.sort();
    rows.dedup();
    let _ = writeln!(s, "interfaces HID ({}):", rows.len());
    for r in &rows {
        let _ = writeln!(s, "{r}");
    }
    let t = std::time::Instant::now();
    let ghub = ghub::read_once();
    let ghub_time = t.elapsed();
    let t = std::time::Instant::now();
    let (found, voltage_only) = scan(ghub.as_deref().unwrap_or_default());
    let _ = writeln!(s, "leitura Logitech (HID++): {} aparelho(s) em {:?}", found.len(), t.elapsed());
    for b in &found {
        let _ = writeln!(s, "  {b:?}");
    }
    let _ = writeln!(s, "  algum só informa a tensão (usa a porcentagem do G HUB, se ele estiver aberto): {voltage_only}");
    let _ = match &ghub {
        Some(v) => writeln!(s, "G HUB: respondeu em {ghub_time:?}: {v:?}"),
        None => writeln!(s, "G HUB: não está aberto (ou não respondeu)"),
    };
    s
}

/// Ids dos relatórios de feature declarados por uma interface (para pedir cada um, só leitura).
unsafe fn feature_ids(pp: PHIDP_PREPARSED_DATA, caps: &HIDP_CAPS) -> Vec<u8> {
    let mut ids = Vec::new();
    let mut n = caps.NumberFeatureButtonCaps;
    if n > 0 {
        let mut v: Vec<HIDP_BUTTON_CAPS> = vec![std::mem::zeroed(); n as usize];
        if HidP_GetButtonCaps(HidP_Feature, v.as_mut_ptr(), &mut n, pp) == HIDP_STATUS_SUCCESS {
            ids.extend(v[..n as usize].iter().map(|c| c.ReportID));
        }
    }
    let mut n = caps.NumberFeatureValueCaps;
    if n > 0 {
        let mut v: Vec<HIDP_VALUE_CAPS> = vec![std::mem::zeroed(); n as usize];
        if HidP_GetValueCaps(HidP_Feature, v.as_mut_ptr(), &mut n, pp) == HIDP_STATUS_SUCCESS {
            ids.extend(v[..n as usize].iter().map(|c| c.ReportID));
        }
    }
    ids.sort_unstable();
    ids.dedup();
    ids
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ")
}

/// Captura SÓ DE LEITURA de um aparelho (qualquer marca) para descobrir por onde ele informa a bateria:
/// pede cada relatório de feature declarado (leitura, nunca escrita) e escuta os relatórios de entrada por
/// `seconds` segundos, anotando só os que mudam. Nada é enviado ao aparelho além do pedido de leitura.
pub fn capture_text(vid: u16, pid: u16, seconds: u32) -> String {
    use std::fmt::Write as _;
    struct Item {
        label: String,
        in_len: usize,
        path: Vec<u16>,
    }
    let mut s = String::new();
    let mut items: Vec<Item> = Vec::new();
    for p in hid_paths() {
        unsafe {
            let Ok(h) = CreateFileW(PCWSTR(p.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None) else {
                continue;
            };
            let mut attr = HIDD_ATTRIBUTES { Size: size_of::<HIDD_ATTRIBUTES>() as u32, ..Default::default() };
            if HidD_GetAttributes(h, &mut attr) && attr.VendorID == vid && attr.ProductID == pid {
                let mut pp = PHIDP_PREPARSED_DATA::default();
                if HidD_GetPreparsedData(h, &mut pp) {
                    let mut caps = HIDP_CAPS::default();
                    if HidP_GetCaps(pp, &mut caps) == HIDP_STATUS_SUCCESS {
                        let label = format!("página {:04X} uso {:04X}", caps.UsagePage, caps.Usage);
                        let _ = writeln!(
                            s,
                            "\n[{label}]  entrada {}B  saída {}B  feature {}B",
                            caps.InputReportByteLength, caps.OutputReportByteLength, caps.FeatureReportByteLength
                        );
                        let _ = writeln!(s, "  relatórios: {}", report_summary(pp, &caps));
                        if caps.FeatureReportByteLength > 0 {
                            let mut ids = feature_ids(pp, &caps);
                            if ids.is_empty() {
                                ids.push(0);
                            }
                            for id in ids {
                                let mut buf = vec![0u8; caps.FeatureReportByteLength as usize];
                                buf[0] = id;
                                if HidD_GetFeature(h, buf.as_mut_ptr() as *mut c_void, buf.len() as u32) {
                                    let nonzero = buf.iter().filter(|&&b| b != 0).count();
                                    let shown = &buf[..buf.len().min(96)];
                                    let _ = writeln!(
                                        s,
                                        "  feature id {id}: {} bytes, {nonzero} diferentes de zero: {}{}",
                                        buf.len(),
                                        hex(shown),
                                        if buf.len() > shown.len() { " …" } else { "" }
                                    );
                                } else {
                                    let _ = writeln!(s, "  feature id {id}: o aparelho não respondeu (erro {})", GetLastError().0);
                                }
                            }
                        }
                        if caps.InputReportByteLength > 0 {
                            items.push(Item { label: label.clone(), in_len: caps.InputReportByteLength as usize, path: p.clone() });
                        }
                    }
                    let _ = HidD_FreePreparsedData(pp);
                }
            }
            let _ = CloseHandle(h);
        }
    }
    let _ = writeln!(s, "\n--- escuta de {seconds} s (só relatórios que mudam; t em milissegundos) ---");
    let threads: Vec<_> = items
        .into_iter()
        .map(|it| {
            std::thread::spawn(move || {
                let mut lines: Vec<String> = Vec::new();
                unsafe {
                    let h = match CreateFileW(
                        PCWSTR(it.path.as_ptr()),
                        GENERIC_READ.0,
                        FILE_SHARE_READ | FILE_SHARE_WRITE,
                        None,
                        OPEN_EXISTING,
                        FILE_FLAG_OVERLAPPED,
                        None,
                    ) {
                        Ok(h) => h,
                        Err(e) => {
                            lines.push(format!("  não dá para escutar (o Windows reserva este canal): {}", e.message().trim()));
                            return (it.label, lines);
                        }
                    };
                    let Ok(ev) = CreateEventW(None, true, false, None) else {
                        let _ = CloseHandle(h);
                        return (it.label, lines);
                    };
                    let dev = Dev { h, ev, in_len: it.in_len, out_len: 0 };
                    let t0 = std::time::Instant::now();
                    let (mut last, mut count): (Option<Vec<u8>>, u32) = (None, 0);
                    while t0.elapsed().as_secs() < seconds as u64 && lines.len() < 200 {
                        if let Some(r) = dev.read(200) {
                            count += 1;
                            if last.as_ref() != Some(&r) {
                                lines.push(format!("  t={:>6}  {}", t0.elapsed().as_millis(), hex(&r)));
                                last = Some(r);
                            }
                        }
                    }
                    lines.push(format!("  {count} relatório(s) recebido(s) no total"));
                }
                (it.label, lines)
            })
        })
        .collect();
    for t in threads {
        if let Ok((label, lines)) = t.join() {
            let _ = writeln!(s, "[{label}]");
            for l in lines {
                let _ = writeln!(s, "{l}");
            }
        }
    }
    s
}

/// Releitura rápida dos aparelhos conhecidos (poucas dezenas de ms quando respondem): a porcentagem e o
/// "carregando" aparecem logo, e um aparelho que parou de responder é percebido em poucos segundos.
pub fn scan_quick(targets: &[Target], ghub: &[ghub::Device]) -> Vec<Probe> {
    targets
        .iter()
        .filter_map(|t| {
            let gauge = t.gauge?;
            let reading = open(&t.path, t.in_len, t.out_len).map_or(Reading::Silent, |dev| dev.read_gauge(t.idx, gauge, t.first_ms()));
            Some(t.probe(gauge, reading, ghub))
        })
        .collect()
}

/// Varre os dispositivos Logitech HID++. Os aparelhos em `known` não são testados de novo (a releitura
/// rápida cuida deles) e continuam na lista mesmo desligados; só as posições ainda desconhecidas são
/// testadas, com tempo curto, para um mouse ou teclado ligado depois ser achado logo. A primeira varredura
/// (`known` vazio) espera mais, porque um aparelho em repouso demora a acordar.
pub fn scan_full(known: &[Target], ghub: &[ghub::Device]) -> Scan {
    let first = known.is_empty();
    let mut out: Vec<Battery> = Vec::new();
    let mut targets: Vec<Target> = Vec::new();
    let (short, long): (Vec<_>, Vec<_>) =
        hid_paths().into_iter().filter_map(|p| inspect(&p).map(|i| (p, i))).partition(|(_, (_, _, out_len))| *out_len == 7);
    let empty: Vec<(String, Vec<u8>)> = short
        .iter()
        .filter(|(_, (info, _, _))| info.is_receiver)
        .filter_map(|(path, (_, in_len, out_len))| Some((receiver_key(path), empty_slots(&open(path, *in_len, *out_len)?))))
        .collect();
    #[cfg(debug_assertions)]
    eprintln!("[hid] posições vazias por receptor: {empty:?}");
    for (path, (info, in_len, out_len)) in long {
        // Ligado direto (cabo ou Bluetooth) é um aparelho só: se já é conhecido, não há mais nada a procurar aqui.
        if !info.is_receiver {
            if let Some(k) = known.iter().find(|k| k.path == path) {
                targets.push(k.clone());
                continue;
            }
        }
        let Some(dev) = open(&path, in_len, out_len) else { continue };
        let key = receiver_key(&path);
        let is_empty = |idx: u8| info.is_receiver && empty.iter().any(|(k, slots)| *k == key && slots.contains(&idx));
        let indices: &[u8] = if info.is_receiver { &[1, 2, 3, 4, 5, 6] } else { &[0xFF, 0x00] };
        for &idx in indices {
            if let Some(k) = known.iter().find(|k| k.path == path && k.idx == idx) {
                targets.push(k.clone());
                continue;
            }
            if is_empty(idx) {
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
            // Parou de responder no meio da identificação: fica para a próxima descoberta, em vez de ser guardado
            // com o nome errado ou como aparelho sem bateria.
            let Some((name, kind)) = dev.name_and_kind(idx) else { continue };
            let Ok(gauge) = Gauge::find(|id| dev.feature_index(idx, id, 500)) else { continue };
            #[cfg(debug_assertions)]
            eprintln!("[hid]   nome={name:?} tipo={kind:?} bateria={gauge:?}");
            let target = Target { path: path.clone(), in_len, out_len, idx, is_receiver: info.is_receiver, pid: info.pid, name, kind, gauge };
            if let Some(g) = gauge {
                let b = target.probe(g, dev.read_gauge(idx, g, 500), ghub).battery;
                match out.iter_mut().find(|o| o.name == b.name && o.kind == b.kind) {
                    Some(existing) => {
                        if b.online && !existing.online {
                            *existing = b;
                        }
                    }
                    None => out.push(b),
                }
            }
            targets.push(target);
            if !info.is_receiver {
                break;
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

    fn target(name: &str, gauge: Gauge, is_receiver: bool) -> Target {
        Target { path: vec![], in_len: 20, out_len: 20, idx: 1, is_receiver, pid: 0x0B1F, name: name.into(), kind: Kind::Mouse, gauge: Some(gauge) }
    }

    #[test]
    fn device_goes_off_when_its_receiver_is_unplugged() {
        let mut t = Tracker::default();
        t.update(vec![bat("A", Some(50), true, true), bat("B", Some(20), false, true)]);
        t.mark_missing(&[target("B", Gauge::Unified, true)]);
        let out = t.refresh(vec![]);
        assert!(!out[0].online && !out[0].charging && out[0].percent == Some(50));
        assert!(out[1].online);
    }

    #[test]
    fn same_device_on_cable_and_receiver_uses_the_best_answer() {
        let mut t = Tracker::default();
        t.update(vec![bat("M", Some(60), false, true)]);
        // No cabo, a posição dele no receptor fica muda.
        for _ in 0..3 {
            let out = t.refresh(vec![probe("M", None, false, false, false), probe("M", Some(61), true, true, true)]);
            assert!(out.len() == 1 && out[0].online && out[0].charging && out[0].percent == Some(61));
        }
        // Mudo nos dois lugares na mesma passada conta como uma falta só.
        let silent = || vec![probe("M", None, false, false, false), probe("M", None, false, false, false)];
        assert!(t.refresh(silent())[0].online);
        assert!(!t.refresh(silent())[0].online);
    }

    /// Relatório longo com estes primeiros bytes.
    fn long(bytes: &[u8]) -> Vec<u8> {
        let mut v = bytes.to_vec();
        v.resize(20, 0);
        v
    }

    #[test]
    fn replies_are_matched_to_the_request_that_caused_them() {
        let req: [u8; 20] = long(&[LONG_REPORT, 0xFF, 0x08, SWID]).try_into().unwrap();
        let ok = |r: &[u8]| match match_reply(&req, r) {
            Some(Reply::Ok(p)) => p,
            other => panic!("{other:?}"),
        };
        assert_eq!(ok(&long(&[0x11, 0xFF, 0x08, SWID, 0x10, 0x41, 0x03]))[..3], [0x10, 0x41, 0x03]);
        assert_eq!(ok(&[0x11, 0xFF, 0x08, SWID, 0x10]).len(), 16); // curta: completada com zeros
        // Outro programa, outra posição, outro recurso e relatório curto demais.
        for r in [&long(&[0x11, 0xFF, 0x08, 0x01])[..], &long(&[0x11, 0x01, 0x08, SWID]), &long(&[0x11, 0xFF, 0x07, SWID]), &[0x11, 0xFF]] {
            assert_eq!(match_reply(&req, r), None);
        }
        // G733 desligado atrás do dongle (captura real), e receptor que não alcança o aparelho.
        assert_eq!(match_reply(&req, &long(&[0x11, 0xFF, 0xFF, 0x08, SWID, 0x05])), Some(Reply::Refused(5)));
        assert_eq!(match_reply(&req, &[0x10, 0xFF, 0x8F, 0x08, SWID, 0x09, 0x00]), Some(Reply::Silent));
    }

    #[test]
    fn a_refusal_means_off_but_busy_does_not() {
        assert_eq!(Reply::Refused(5).as_reading(), Reading::Off);
        assert_eq!(Reply::Refused(ERR_BUSY).as_reading(), Reading::Silent);
        assert_eq!(Reply::Silent.as_reading(), Reading::Silent);
    }

    #[test]
    fn battery_answers_are_decoded() {
        use Level::{Millivolts, Percent, Unknown};
        let check = |g: Gauge, p: &[u8], level, charging| assert_eq!(g.decode(&long(p)), Reading::On { level, charging }, "{g:?} {p:02X?}");
        // Leituras reais do G733 sem fio e no cabo.
        check(Gauge::Adc, &[0x0F, 0xC9, 0x01], Millivolts(4041), false);
        check(Gauge::Adc, &[0x10, 0x35, 0x03], Millivolts(4149), true);
        assert_eq!(Gauge::Adc.decode(&long(&[0, 0, 0x01])), Reading::Silent);
        check(Gauge::Unified, &[52, 4, 0], Percent(52), false);
        check(Gauge::Unified, &[80, 8, 1], Percent(80), true);
        check(Gauge::Unified, &[0, 4, 0], Percent(50), false); // só informa o nível aproximado
        check(Gauge::Level, &[70, 50, 0], Percent(70), false);
        check(Gauge::Level, &[0, 0, 1], Unknown, true); // não mede enquanto carrega
        check(Gauge::Level, &[0, 0, 3], Percent(100), true);
        check(Gauge::Voltage, &[0x0F, 0x3C, 0x00], Millivolts(3900), false);
        check(Gauge::Voltage, &[0x10, 0x04, 0x80], Millivolts(4100), true);
        check(Gauge::Voltage, &[0x10, 0x68, 0x81], Percent(100), true);
    }

    #[test]
    fn a_device_that_stops_answering_is_not_taken_for_a_wired_one() {
        assert_eq!(Gauge::find(|id| Ok((id == 0x1F20).then_some(8))), Ok(Some(Gauge::Adc)));
        assert_eq!(Gauge::find(|_| Ok(None)), Ok(None));
        assert_eq!(Gauge::find(|id| if id == 0x1000 { Err(NoAnswer) } else { Ok(None) }), Err(NoAnswer));
    }

    #[test]
    fn g_hub_percent_replaces_the_voltage_estimate() {
        let t = target("H", Gauge::Adc, false);
        let r = Reading::On { level: Level::Millivolts(4149), charging: true };
        let percent = |pid, percent| t.probe(Gauge::Adc, r, &[ghub::Device { pid, kind: Kind::Mouse, percent }]).battery.percent.unwrap();
        assert_eq!(percent(0x0B1F, 51), 51);
        // Outro aparelho no G HUB, ou G HUB fechado: estimativa pela tensão (49 % medidos nesta tensão).
        assert_eq!(percent(0x0AAA, 12), 49);
        let b = t.probe(Gauge::Adc, r, &[]).battery;
        assert!(b.percent == Some(49) && b.charging && b.online);
        // Quem informa a porcentagem pronta não depende do G HUB.
        let r = Reading::On { level: Level::Percent(52), charging: false };
        let b = t.probe(Gauge::Unified, r, &[ghub::Device { pid: 0x0B1F, kind: Kind::Mouse, percent: 51 }]).battery;
        assert_eq!(b.percent, Some(52));
    }

    #[test]
    fn other_voltage_only_devices_keep_the_last_percent_while_charging() {
        let t = target("M", Gauge::Voltage, true);
        let read = |mv, charging| t.probe(Gauge::Voltage, Reading::On { level: Level::Millivolts(mv), charging }, &[]);
        let before = read(3778, false).battery;
        assert_eq!(before.percent, Some(40));
        let mut tracker = Tracker::default();
        tracker.update(vec![before]);
        let out = tracker.refresh(vec![read(4150, true)]);
        assert!(out[0].charging && out[0].online && out[0].percent == Some(40));
    }

    #[test]
    fn empty_receiver_slots_are_recognised() {
        assert!(is_empty_slot_reply(&[0x10, 0xFF, 0x8F, 0x83, 0xB5, 0x09, 0x00])); // captura real
        assert!(!is_empty_slot_reply(&[0x10, 0x01, 0x41, 0x11, 0xA2, 0x00, 0x00]));
        assert_eq!(trusted_empty_slots(vec![2, 3, 4, 5, 6]), vec![2, 3, 4, 5, 6]);
        assert!(trusted_empty_slots(vec![1, 2, 3, 4, 5, 6]).is_empty()); // receptor que não usa este registro
        // As duas coleções do mesmo receptor têm a mesma chave; outro receptor, não.
        let key = |s: &str| receiver_key(&s.encode_utf16().collect::<Vec<_>>());
        let short = key(r"\\?\hid#vid_046d&pid_c54d&mi_02&col01#7&1f72715b&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}");
        assert_eq!(short, key(r"\\?\HID#VID_046D&PID_C54D&MI_02&Col02#7&1f72715b&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}"));
        assert_ne!(short, key(r"\\?\hid#vid_046d&pid_c54d&mi_02&col01#7&2a00aaaa&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}"));
    }

    #[test]
    fn charging_curve_matches_g_hub_readings() {
        // Leituras do G HUB com o G733 no cabo.
        for (mv, g_hub) in [(4149, 49), (4159, 54), (4166, 57), (4172, 59), (4176, 61), (4179, 63), (4181, 68), (4182, 74), (4184, 81), (4187, 93), (4191, 99)] {
            let p = i32::from(charging_voltage_to_percent(mv));
            assert!((p - g_hub).abs() <= 1, "{mv} mV: {p} % em vez de {g_hub} %");
        }
        let mut last = 0;
        for mv in 3400..=4300 {
            let p = charging_voltage_to_percent(mv);
            assert!(p >= last, "queda em {mv} mV");
            last = p;
        }
        assert_eq!(last, 100);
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