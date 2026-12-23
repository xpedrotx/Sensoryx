//! Modo de diagnóstico (`sensoryx.exe --diag`): grava um arquivo de texto com o que o app consegue ler neste PC
//! (CPU, placa de vídeo, FPS). Serve para descobrir por que um sensor não aparece em outro hardware.
//! Só leva nomes de componentes e valores de sensores: nada pessoal (sem nome do PC nem do usuário).

use crate::{cpu, fps, genbat, gpu, hidpp};
use std::{fmt::Write as _, path::PathBuf};
use windows::{
    core::{w, HSTRING},
    Win32::{
        System::Com::CoTaskMemFree,
        UI::{
            Shell::{FOLDERID_Desktop, SHGetKnownFolderPath, KF_FLAG_DEFAULT},
            WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, MB_OK},
        },
    },
};

/// Área de Trabalho do usuário, que pode estar dentro do OneDrive.
fn desktop() -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?;
        let dir = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0 as *const _));
        dir.filter(|d| d.is_dir())
    }
}

/// Salva o texto na Área de Trabalho, para ser fácil de achar (ou na pasta temporária, se não der).
fn save_text(name: &str, text: &str) -> PathBuf {
    let path = desktop().unwrap_or_else(std::env::temp_dir).join(name);
    if std::fs::write(&path, text).is_ok() {
        return path;
    }
    let path = std::env::temp_dir().join(name);
    let _ = std::fs::write(&path, text);
    path
}

/// Versão do Windows pelo `RtlGetVersion` (não depende do idioma nem da página de código do console).
fn windows_version() -> String {
    #[repr(C)]
    struct OsVersionInfo {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        csd: [u16; 128],
    }
    unsafe {
        let Ok(lib) = libloading::Library::new("ntdll.dll") else { return "desconhecido".into() };
        let Ok(f) = lib.get::<unsafe extern "system" fn(*mut OsVersionInfo) -> i32>(b"RtlGetVersion\0") else {
            return "desconhecido".into();
        };
        let mut v: OsVersionInfo = std::mem::zeroed();
        v.size = std::mem::size_of::<OsVersionInfo>() as u32;
        if f(&mut v) != 0 {
            return "desconhecido".into();
        }
        format!("{}.{} (compilação {})", v.major, v.minor, v.build)
    }
}

/// `true` se o Sensoryx já está rodando (o app principal reserva este nome enquanto existe).
fn app_running() -> bool {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE},
    };
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, w!("Local\\SensoryxMainInstance")) {
            Ok(h) => {
                let _ = CloseHandle(h);
                true
            }
            Err(_) => false,
        }
    }
}

/// Aparelhos para os quais o Windows já conhece a bateria (Bluetooth e outros): é por onde dá para ler a
/// porcentagem de mouses e fones de qualquer marca sem protocolo próprio.
fn windows_battery_text() -> String {
    use std::fmt::Write as _;
    use windows::{
        core::{GUID, PCWSTR},
        Win32::{
            Devices::{DeviceAndDriverInstallation::*, Properties::DEVPROPTYPE},
            Foundation::DEVPROPKEY,
        },
    };
    let battery = DEVPROPKEY { fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5), pid: 2 };
    let friendly = DEVPROPKEY { fmtid: GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0), pid: 14 };
    let desc = DEVPROPKEY { fmtid: GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0), pid: 2 };
    let class = DEVPROPKEY { fmtid: GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0), pid: 9 };
    let mut devices: Vec<String> = Vec::new();
    let mut s = String::new();
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(None, PCWSTR::null(), None, DIGCF_ALLCLASSES | DIGCF_PRESENT) else {
            return "não foi possível listar os dispositivos\n".into();
        };
        let text = |d: &SP_DEVINFO_DATA, key: &DEVPROPKEY| -> String {
            let mut ty = DEVPROPTYPE::default();
            let mut buf = [0u8; 512];
            if SetupDiGetDevicePropertyW(set, d, key, &mut ty, Some(&mut buf), None, 0).is_err() {
                return String::new();
            }
            let w: Vec<u16> = buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
            String::from_utf16_lossy(&w)
        };
        let mut found = 0;
        let mut i = 0u32;
        loop {
            let mut d = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(set, i, &mut d).is_err() {
                break;
            }
            i += 1;
            let cls = text(&d, &class);
            if matches!(cls.as_str(), "Bluetooth" | "AudioEndpoint" | "MEDIA") {
                let mut name = text(&d, &friendly);
                if name.is_empty() {
                    name = text(&d, &desc);
                }
                devices.push(format!("  {cls}: {name}"));
            }
            let mut ty = DEVPROPTYPE::default();
            let mut b = [0u8; 4];
            if SetupDiGetDevicePropertyW(set, &d, &battery, &mut ty, Some(&mut b), None, 0).is_ok() {
                let mut name = text(&d, &friendly);
                if name.is_empty() {
                    name = text(&d, &desc);
                }
                let _ = writeln!(s, "  {name:?}: {}%", b[0]);
                found += 1;
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
        if found == 0 {
            s.push_str("  nenhum aparelho informa bateria ao Windows\n");
        }
    }
    devices.sort();
    devices.dedup();
    let _ = writeln!(s, "dispositivos de áudio e Bluetooth conectados ({}):", devices.len());
    for d in &devices {
        let _ = writeln!(s, "{d}");
    }
    s
}

pub fn run() {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_default();

    let mut s = String::new();
    let _ = writeln!(s, "Sensoryx {} — diagnóstico", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(s, "Windows: {}", windows_version());

    let _ = writeln!(s, "\n[CPU]");
    s.push_str(&cpu::diagnose_text(&exe_dir.join("modules")));

    let _ = writeln!(s, "\n[Placa de vídeo — NVIDIA (NVML)]");
    match gpu::NvmlGpu::open() {
        Some(g) => {
            let st = g.stats();
            let _ = writeln!(
                s,
                "{:?}  temperatura={:?} °C  uso={:?}%  potência={:?} W  VRAM usada={:?} MB",
                st.name, st.temp, st.usage, st.power_w, st.vram_used_mb
            );
        }
        None => {
            let _ = writeln!(s, "não encontrada (normal em placa AMD ou Intel)");
        }
    }

    let _ = writeln!(s, "\n[Placa de vídeo — driver do Windows (qualquer marca)]");
    s.push_str(&gpu::kmt_diagnose_text());
    match gpu::Gpu::open() {
        Some(g) => {
            let st = g.stats();
            let _ = writeln!(s, "escolhida pelo app: {:?}  temperatura={:?} °C", st.name, st.temp);
        }
        None => {
            let _ = writeln!(s, "escolhida pelo app: nenhuma");
        }
    }

    let _ = writeln!(s, "\n[Uso e memória da placa pelos contadores do Windows (qualquer marca)]");
    match gpu::KmtGpu::open() {
        Some(k) => {
            k.stats(); // primeira amostra: o uso é calculado entre duas leituras
            std::thread::sleep(std::time::Duration::from_millis(1500));
            let st = k.stats();
            let _ = writeln!(s, "{:?}  uso={:?}%  VRAM usada={:?} MB", st.name, st.usage, st.vram_used_mb);
        }
        None => {
            let _ = writeln!(s, "indisponível");
        }
    }

    let _ = writeln!(s, "\n[Mouse, fone e outros aparelhos]");
    s.push_str(&hidpp::diagnose_text());
    let _ = writeln!(s, "bateria que o Windows já conhece:");
    s.push_str(&windows_battery_text());
    let _ = writeln!(s, "leitura genérica (sem protocolo da marca), o que o app mostraria:");
    let generic = genbat::read_all();
    if generic.is_empty() {
        s.push_str("  nenhum aparelho (nem pelo Windows, nem pela página HID de bateria)\n");
    }
    for b in &generic {
        let _ = writeln!(s, "  {:?} {:?}: {:?}%  carregando={}", b.kind, b.name, b.percent, b.charging);
    }

    let _ = writeln!(s, "\n[FPS]");
    if app_running() {
        // Iniciar a sessão de eventos de vídeo derrubaria a do app em execução, então não testa.
        let _ = writeln!(s, "sessão de eventos de vídeo: não testada (o Sensoryx está aberto e já usa essa sessão)");
    } else {
        let ok = fps::start();
        let _ = writeln!(s, "sessão de eventos de vídeo iniciada: {ok}");
        fps::stop();
    }
    let _ = writeln!(s, "taxa de atualização da tela: {:?} Hz", fps::display_hz());

    let path = save_text("sensoryx-diagnostico.txt", &s);

    let msg = format!(
        "O diagnóstico foi salvo em:\n\n{}\n\nEnvie esse arquivo para quem está ajudando a testar o Sensoryx.",
        path.display()
    );
    unsafe {
        MessageBoxW(None, &HSTRING::from(msg), w!("Sensoryx"), MB_OK | MB_ICONINFORMATION);
    }
}

/// `sensoryx.exe --mouse [VID:PID]`: captura só de leitura de um mouse/aparelho sem protocolo conhecido, para
/// descobrir por onde ele informa a bateria. Por padrão, o receptor do Delux M900 Pro (1D57:FA73).
pub fn mouse_run(vid: u16, pid: u16, seconds: u32) {
    let intro = format!(
        "Vou ouvir o aparelho {vid:04X}:{pid:04X} por {seconds} segundos (só leitura, nada é enviado ou alterado).\n\n\
         Depois de clicar em OK, mexa o mouse, clique nos botões e aperte o botão de DPI. \
         Se o programa do fabricante estiver aberto, anote a porcentagem de bateria que ele mostra agora."
    );
    // Em debug (testes aqui) não abre janelas: escuta direto e imprime no console.
    if !cfg!(debug_assertions) {
        unsafe {
            MessageBoxW(None, &HSTRING::from(intro), w!("Sensoryx"), MB_OK | MB_ICONINFORMATION);
        }
    }
    let mut s = String::new();
    let _ = writeln!(s, "Sensoryx {} — captura do aparelho {vid:04X}:{pid:04X}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(s, "Windows: {}", windows_version());
    s.push_str(&hidpp::capture_text(vid, pid, seconds));
    if cfg!(debug_assertions) {
        println!("{s}");
        return;
    }

    let path = save_text("sensoryx-mouse.txt", &s);
    let msg = format!("A captura foi salva em:\n\n{}\n\nEnvie esse arquivo (e a porcentagem que você anotou).", path.display());
    unsafe {
        MessageBoxW(None, &HSTRING::from(msg), w!("Sensoryx"), MB_OK | MB_ICONINFORMATION);
    }
}
