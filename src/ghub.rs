//! Porcentagem de bateria informada pelo Logitech G HUB, quando ele está aberto.
//!
//! O G733 e alguns mouses e teclados Logitech só informam a *tensão* da bateria. Fora do cabo dá para estimar a
//! porcentagem por ela, mas o carregador empurra a tensão para cima e a estimativa perde a precisão. O G HUB já faz
//! essa conta e a publica, para a própria tela dele, num WebSocket local (`ws://127.0.0.1:9010`, protocolo `json`).
//!
//! Aqui só há leitura (`GET`): nada é alterado no G HUB e nada sai do computador. A interface não é documentada pela
//! Logitech; se ela mudar, ou se o G HUB estiver fechado, o app volta sozinho à estimativa pela tensão.

use crate::hidpp::Kind;
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

const PORT: u16 = 9010;
/// Maior mensagem aceita (a lista de aparelhos tem cerca de 20 KB).
const MAX_MESSAGE: u64 = 1 << 20;
const IO_TIMEOUT: Duration = Duration::from_secs(3);
/// Intervalo entre leituras da bateria.
const POLL_EVERY: Duration = Duration::from_secs(5);
/// Intervalo para reler a lista de aparelhos (percebe um headset ligado depois).
const LIST_EVERY: Duration = Duration::from_secs(30);
/// Espera antes de procurar o G HUB de novo, quando ele não está aberto.
const RETRY_EVERY: Duration = Duration::from_secs(20);

/// Um aparelho com bateria listado (e ligado) no G HUB.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub pid: u16,
    pub kind: Kind,
    pub percent: u8,
}

/// Últimas leituras do G HUB. Vazia quando ele está fechado ou parou de responder.
pub type Shared = Arc<Mutex<Vec<Device>>>;

/// Porcentagem do G HUB para um aparelho. Com `pid` (aparelho ligado direto ao PC) a identificação é exata; atrás de
/// um receptor o PID é o do receptor, então só vale se houver um único aparelho desse tipo.
pub fn percent_for(devices: &[Device], pid: Option<u16>, kind: Kind) -> Option<u8> {
    if let Some(pid) = pid {
        return devices.iter().find(|d| d.pid == pid).map(|d| d.percent);
    }
    let mut same = devices.iter().filter(|d| d.kind == kind);
    match (same.next(), same.next()) {
        (Some(d), None) => Some(d.percent),
        _ => None,
    }
}

/// Acompanha o G HUB numa thread própria. Só se conecta enquanto `needed` estiver ligado (há um aparelho que só
/// informa a tensão): quem não tem um desses nunca gera essa conexão.
pub fn watch(needed: Arc<AtomicBool>) -> Shared {
    let shared = Shared::default();
    let out = Arc::clone(&shared);
    std::thread::spawn(move || {
        let publish = |v: Vec<Device>| {
            if let Ok(mut g) = out.lock() {
                *g = v;
            }
        };
        loop {
            if !needed.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
            if let Some(mut client) = Client::connect(PORT) {
                while needed.load(Ordering::Relaxed) {
                    let Some(devices) = client.devices() else { break };
                    publish(devices);
                    std::thread::sleep(POLL_EVERY);
                }
            }
            publish(Vec::new());
            std::thread::sleep(RETRY_EVERY);
        }
    });
    shared
}

/// Leitura única, para o diagnóstico: `None` = G HUB fechado ou sem resposta.
pub fn read_once() -> Option<Vec<Device>> {
    Client::connect(PORT)?.devices()
}

/// Aparelho da lista do G HUB, antes de ler a bateria dele.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    id: String,
    pid: u16,
    kind: Kind,
}

fn kind_of(device_type: &str) -> Kind {
    match device_type {
        "HEADSET" => Kind::Headset,
        "MOUSE" => Kind::Mouse,
        "KEYBOARD" => Kind::Keyboard,
        _ => Kind::Other,
    }
}

/// Aparelhos ligados na resposta de `/devices/list`. O id entra no próximo pedido, então só passa se for simples.
fn parse_list(msg: &Json) -> Vec<Entry> {
    let Some(items) = msg.get("payload").and_then(|p| p.get("deviceInfos")).and_then(Json::items) else { return Vec::new() };
    items
        .iter()
        .filter(|d| d.get("state").and_then(Json::text) == Some("ACTIVE"))
        .filter_map(|d| {
            let id = d.get("id")?.text()?;
            let simple = !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
            simple.then(|| Entry {
                id: id.to_string(),
                pid: d.get("pid").and_then(Json::number).filter(|n| (1.0..=65535.0).contains(n)).map_or(0, |n| n as u16),
                kind: kind_of(d.get("deviceType").and_then(Json::text).unwrap_or("")),
            })
        })
        .collect()
}

/// Porcentagem na resposta de `/battery/<id>/state` (`None` = o aparelho não tem bateria).
fn parse_percent(msg: &Json) -> Option<u8> {
    let n = msg.get("payload")?.get("percentage")?.number()?;
    (0.0..=100.0).contains(&n).then(|| n.round() as u8)
}

/// Cliente WebSocket mínimo (RFC 6455), só para o endereço local.
struct Client {
    stream: TcpStream,
    seq: u32,
    list: Vec<Entry>,
    list_at: Option<Instant>,
}

impl Client {
    fn connect(port: u16) -> Option<Self> {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(500)).ok()?;
        stream.set_read_timeout(Some(IO_TIMEOUT)).ok()?;
        stream.set_write_timeout(Some(IO_TIMEOUT)).ok()?;
        // A chave só existe para o servidor provar que fala WebSocket; numa conexão local ela pode ser fixa.
        let hello = format!(
            "GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Key: U2Vuc29yeXhCYXRlcmlhMQ==\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: json\r\n\r\n"
        );
        stream.write_all(hello.as_bytes()).ok()?;
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if head.len() > 8192 {
                return None;
            }
            stream.read_exact(&mut byte).ok()?;
            head.push(byte[0]);
        }
        head.starts_with(b"HTTP/1.1 101").then_some(Self { stream, seq: 0, list: Vec::new(), list_at: None })
    }

    /// Aparelhos ligados e a bateria de cada um. `None` = a conexão caiu ou o G HUB parou de responder.
    fn devices(&mut self) -> Option<Vec<Device>> {
        if self.list_at.is_none_or(|t| t.elapsed() >= LIST_EVERY) {
            self.list = parse_list(&self.get("/devices/list")?);
            self.list_at = Some(Instant::now());
        }
        let mut out = Vec::new();
        for e in self.list.clone() {
            let msg = self.get(&format!("/battery/{}/state", e.id))?;
            if let Some(percent) = parse_percent(&msg) {
                out.push(Device { pid: e.pid, kind: e.kind, percent });
            }
        }
        Some(out)
    }

    /// Pedido de leitura; ignora os avisos de outros assuntos que chegarem antes da resposta.
    fn get(&mut self, path: &str) -> Option<Json> {
        self.seq = self.seq.wrapping_add(1);
        let id = format!("sensoryx-{}", self.seq);
        self.send(OP_TEXT, format!(r#"{{"msgId":"{id}","verb":"GET","path":"{path}"}}"#).as_bytes())?;
        let t0 = Instant::now();
        while t0.elapsed() < IO_TIMEOUT {
            let Some(msg) = Json::parse(&self.message()?) else { continue };
            if msg.get("msgId").and_then(Json::text) == Some(&id) {
                return Some(msg);
            }
        }
        None
    }

    fn send(&mut self, op: u8, payload: &[u8]) -> Option<()> {
        let mask = (self.seq.wrapping_mul(0x9E37_79B9) ^ 0x5EB5_0B1F).to_be_bytes();
        self.stream.write_all(&encode_frame(op, payload, mask)).ok()
    }

    /// Próxima mensagem completa: junta os pedaços e responde aos "pings" do servidor.
    fn message(&mut self) -> Option<String> {
        let mut msg: Vec<u8> = Vec::new();
        loop {
            let (fin, op, data) = read_frame(&mut self.stream, MAX_MESSAGE - msg.len() as u64)?;
            match op {
                OP_CONTINUATION | OP_TEXT => {
                    msg.extend_from_slice(&data);
                    if fin {
                        return String::from_utf8(msg).ok();
                    }
                }
                OP_PING => self.send(OP_PONG, &data)?,
                OP_PONG => {}
                _ => return None, // fim da conexão ou algo inesperado
            }
        }
    }
}

const OP_CONTINUATION: u8 = 0x0;
const OP_TEXT: u8 = 0x1;
const OP_PING: u8 = 0x9;
const OP_PONG: u8 = 0xA;

/// Quadro WebSocket completo do cliente (sempre mascarado, como a RFC exige).
fn encode_frame(op: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut f = vec![0x80 | op];
    match payload.len() {
        n if n < 126 => f.push(0x80 | n as u8),
        n if n <= 0xFFFF => {
            f.push(0x80 | 126);
            f.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            f.push(0x80 | 127);
            f.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    f.extend_from_slice(&mask);
    f.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    f
}

/// Lê um quadro do servidor: `(é o último pedaço, tipo, dados)`. Recusa o que passar de `limit` bytes.
fn read_frame(r: &mut impl Read, limit: u64) -> Option<(bool, u8, Vec<u8>)> {
    let mut h = [0u8; 2];
    r.read_exact(&mut h).ok()?;
    if h[1] & 0x80 != 0 {
        return None; // servidor nunca mascara: não é o que esperamos
    }
    let len = match h[1] & 0x7F {
        126 => {
            let mut b = [0u8; 2];
            r.read_exact(&mut b).ok()?;
            u64::from(u16::from_be_bytes(b))
        }
        127 => {
            let mut b = [0u8; 8];
            r.read_exact(&mut b).ok()?;
            u64::from_be_bytes(b)
        }
        n => u64::from(n),
    };
    if len > limit {
        return None;
    }
    let mut data = vec![0u8; len as usize];
    r.read_exact(&mut data).ok()?;
    Some((h[0] & 0x80 != 0, h[0] & 0x0F, data))
}

/// Leitor de JSON pequeno, suficiente para as respostas do G HUB. Qualquer coisa malformada vira `None`.
#[derive(Clone, Debug, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    fn parse(text: &str) -> Option<Json> {
        let mut p = Parser { b: text.as_bytes(), i: 0 };
        let v = p.value(0)?;
        p.space();
        (p.i == p.b.len()).then_some(v)
    }

    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(o) => o.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn text(&self) -> Option<&str> {
        if let Json::Text(s) = self { Some(s) } else { None }
    }

    fn number(&self) -> Option<f64> {
        if let Json::Number(n) = self { Some(*n) } else { None }
    }

    fn items(&self) -> Option<&[Json]> {
        if let Json::Array(a) = self { Some(a) } else { None }
    }
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    /// Limite de aninhamento, para uma resposta malformada não estourar a pilha.
    const MAX_DEPTH: u32 = 64;

    fn space(&mut self) {
        while matches!(self.b.get(self.i), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.i += 1;
        }
    }

    /// Avança se o próximo caractere (fora espaços) for `c`.
    fn eat(&mut self, c: u8) -> bool {
        self.space();
        let hit = self.b.get(self.i) == Some(&c);
        self.i += usize::from(hit);
        hit
    }

    fn word(&mut self, w: &str, v: Json) -> Option<Json> {
        self.b[self.i..].starts_with(w.as_bytes()).then(|| {
            self.i += w.len();
            v
        })
    }

    fn value(&mut self, depth: u32) -> Option<Json> {
        if depth > Self::MAX_DEPTH {
            return None;
        }
        self.space();
        match *self.b.get(self.i)? {
            b'{' => {
                self.i += 1;
                let mut o = Vec::new();
                if self.eat(b'}') {
                    return Some(Json::Object(o));
                }
                loop {
                    self.space();
                    let k = self.string()?;
                    if !self.eat(b':') {
                        return None;
                    }
                    o.push((k, self.value(depth + 1)?));
                    if self.eat(b'}') {
                        return Some(Json::Object(o));
                    }
                    if !self.eat(b',') {
                        return None;
                    }
                }
            }
            b'[' => {
                self.i += 1;
                let mut a = Vec::new();
                if self.eat(b']') {
                    return Some(Json::Array(a));
                }
                loop {
                    a.push(self.value(depth + 1)?);
                    if self.eat(b']') {
                        return Some(Json::Array(a));
                    }
                    if !self.eat(b',') {
                        return None;
                    }
                }
            }
            b'"' => self.string().map(Json::Text),
            b't' => self.word("true", Json::Bool(true)),
            b'f' => self.word("false", Json::Bool(false)),
            b'n' => self.word("null", Json::Null),
            _ => {
                let start = self.i;
                while matches!(self.b.get(self.i), Some(b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')) {
                    self.i += 1;
                }
                std::str::from_utf8(&self.b[start..self.i]).ok()?.parse().ok().map(Json::Number)
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        if self.b.get(self.i) != Some(&b'"') {
            return None;
        }
        self.i += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let c = *self.b.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.b.get(self.i)?;
                    self.i += 1;
                    let ch = match e {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'u' => self.unicode()?,
                        b'"' | b'\\' | b'/' => e as char,
                        _ => return None,
                    };
                    out.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
                }
                _ => out.push(c),
            }
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let h = std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?;
        self.i += 4;
        u32::from_str_radix(h, 16).ok()
    }

    /// Depois de `\u`: um caractere, ou o par de códigos dos que não cabem em 16 bits (emojis).
    fn unicode(&mut self) -> Option<char> {
        let hi = self.hex4()?;
        if !(0xD800..0xDC00).contains(&hi) {
            return Some(char::from_u32(hi).unwrap_or('\u{FFFD}'));
        }
        if !self.b[self.i..].starts_with(b"\\u") {
            return Some('\u{FFFD}');
        }
        self.i += 2;
        let lo = self.hex4()?;
        if !(0xDC00..0xE000).contains(&lo) {
            return Some('\u{FFFD}');
        }
        char::from_u32(0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    // Formato real das respostas do G HUB (2026.8), reduzido aos campos usados.
    const LIST: &str = r#"{"msgId":"1","verb":"GET","path":"/devices/list","payload":{"@type":"x","deviceInfos":[
        {"id":"dev00000000","pid":2847,"deviceType":"HEADSET","displayName":"G733","state":"ACTIVE"},
        {"id":"dev00000001","pid":49294,"deviceType":"MOUSE","displayName":"PRO X2","state":"ACTIVE"},
        {"id":"dev00000002","pid":1,"deviceType":"KEYBOARD","state":"INACTIVE"},
        {"id":"a\"b","pid":2,"deviceType":"MOUSE","state":"ACTIVE"}]}}"#;

    #[test]
    fn list_keeps_only_active_devices_with_safe_ids() {
        let v = parse_list(&Json::parse(LIST).unwrap());
        assert_eq!(
            v,
            [
                Entry { id: "dev00000000".into(), pid: 0x0B1F, kind: Kind::Headset },
                Entry { id: "dev00000001".into(), pid: 49294, kind: Kind::Mouse },
            ]
        );
        assert!(parse_list(&Json::parse(r#"{"payload":{}}"#).unwrap()).is_empty());
    }

    #[test]
    fn percent_is_read_and_out_of_range_is_refused() {
        let p = |s: &str| parse_percent(&Json::parse(s).unwrap());
        assert_eq!(p(r#"{"payload":{"percentage":49,"charging":true}}"#), Some(49));
        assert_eq!(p(r#"{"payload":{"percentage":101}}"#), None);
        assert_eq!(p(r#"{"payload":{"percentage":-1}}"#), None);
        assert_eq!(p(r#"{"result":{"code":"NO_SUCH_PATH"}}"#), None);
    }

    #[test]
    fn matching_uses_pid_or_the_only_device_of_that_kind() {
        let d = |pid, kind, percent| Device { pid, kind, percent };
        let v = [d(0x0B1F, Kind::Headset, 49), d(0xC09F, Kind::Mouse, 52)];
        assert_eq!(percent_for(&v, Some(0x0B1F), Kind::Headset), Some(49));
        assert_eq!(percent_for(&v, Some(0x0AB5), Kind::Headset), None); // outro headset: não chuta
        assert_eq!(percent_for(&v, None, Kind::Mouse), Some(52)); // atrás do receptor, único mouse
        let two = [d(1, Kind::Mouse, 10), d(2, Kind::Mouse, 90)];
        assert_eq!(percent_for(&two, None, Kind::Mouse), None); // dois mouses: não dá para saber qual
        assert_eq!(percent_for(&[], None, Kind::Mouse), None);
    }

    #[test]
    fn json_handles_escapes_nesting_and_malformed_input() {
        let j = Json::parse(r#" {"a":[1,-2.5,1e2,true,false,null],"b":"x\"\\\n\u00e7\ud83c\udfae","c":{}} "#).unwrap();
        assert_eq!(j.get("a").unwrap().items().unwrap()[1].number(), Some(-2.5));
        assert_eq!(j.get("a").unwrap().items().unwrap()[2].number(), Some(100.0));
        assert_eq!(j.get("b").unwrap().text(), Some("x\"\\\nç🎮"));
        for bad in ["", "{", "[1,", "{\"a\"}", "{\"a\":}", "\"abc", "tru", "[1] x", "\"\\u12\"", "\"\\ud800\\u0041", "-", "{a:1}"] {
            assert_eq!(Json::parse(bad), None, "{bad:?}");
        }
        assert_eq!(Json::parse(&"[".repeat(100_000)), None); // não estoura a pilha
        assert_eq!(Json::parse(r#""\ud800""#).unwrap().text(), Some("\u{FFFD}"));
    }

    #[test]
    fn frames_are_masked_and_big_ones_are_refused() {
        let f = encode_frame(OP_TEXT, b"abc", [1, 2, 3, 4]);
        assert_eq!(f, [0x81, 0x83, 1, 2, 3, 4, b'a' ^ 1, b'b' ^ 2, b'c' ^ 3]);
        let big = encode_frame(OP_TEXT, &[7; 300], [0; 4]);
        assert_eq!(&big[..4], [0x81, 0xFE, 1, 44]);
        assert_eq!(read_frame(&mut &[0x81, 2, b'o', b'k'][..], 10), Some((true, OP_TEXT, b"ok".to_vec())));
        assert_eq!(read_frame(&mut &[0x81, 127, 0xFF, 0, 0, 0, 0, 0, 0, 0][..], MAX_MESSAGE), None);
        assert_eq!(read_frame(&mut &[0x81, 5, b'o'][..], 10), None); // cortada no meio
    }

    /// Conversa inteira com um servidor falso: aviso inicial, "ping" no meio, resposta em pedaços e queda da conexão.
    #[test]
    fn talks_to_a_fake_server_with_fragments_and_pings() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut head = Vec::new();
            let mut b = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                s.read_exact(&mut b).unwrap();
                head.push(b[0]);
            }
            s.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n").unwrap();
            let frame = |fin: bool, op: u8, d: &[u8]| {
                let mut f = vec![if fin { 0x80 | op } else { op }, 126];
                f.extend_from_slice(&(d.len() as u16).to_be_bytes());
                f.extend_from_slice(d);
                f
            };
            // Quadros do cliente: curtos e mascarados.
            let request = |s: &mut TcpStream| -> Vec<u8> {
                let mut h = [0u8; 6];
                s.read_exact(&mut h).unwrap();
                let mut d = vec![0u8; (h[1] & 0x7F) as usize];
                s.read_exact(&mut d).unwrap();
                d.iter().enumerate().map(|(i, b)| b ^ h[2 + i % 4]).collect()
            };
            s.write_all(&frame(true, OP_TEXT, br#"{"msgId":"","verb":"OPTIONS","path":"/","origin":"backend"}"#)).unwrap();
            let ask = String::from_utf8(request(&mut s)).unwrap();
            assert!(ask.contains(r#""verb":"GET","path":"/devices/list""#), "{ask}");
            let list = LIST.replacen(r#""msgId":"1""#, r#""msgId":"sensoryx-1""#, 1).into_bytes();
            s.write_all(&frame(false, OP_TEXT, &list[..100])).unwrap();
            s.write_all(&frame(true, OP_PING, b"oi")).unwrap();
            s.write_all(&frame(true, OP_CONTINUATION, &list[100..])).unwrap();
            assert_eq!(request(&mut s), b"oi"); // resposta ao ping
            assert!(String::from_utf8(request(&mut s)).unwrap().contains("/battery/dev00000000/state"));
            s.write_all(&frame(true, OP_TEXT, br#"{"msgId":"sensoryx-2","payload":{"percentage":49,"charging":true}}"#)).unwrap();
            assert!(String::from_utf8(request(&mut s)).unwrap().contains("/battery/dev00000001/state"));
            s.write_all(&frame(true, OP_TEXT, br#"{"msgId":"sensoryx-3","payload":{"percentage":52}}"#)).unwrap();
        });
        let mut c = Client::connect(port).expect("conexão");
        let v = c.devices().expect("aparelhos");
        assert_eq!(percent_for(&v, Some(0x0B1F), Kind::Headset), Some(49));
        assert_eq!(percent_for(&v, None, Kind::Mouse), Some(52));
        server.join().unwrap();
        assert_eq!(c.devices(), None); // o G HUB fechou: volta à estimativa pela tensão
    }
}
