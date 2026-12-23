// No release não abre console; em debug mantém para ver mensagens.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod cpu;
mod diag;
mod fps;
mod genbat;
mod ghub;
mod gpu;
mod hidpp;
mod panel;
mod pawnio;
mod sensors;
mod settings;
mod settings_ui;
mod support;
mod sys;
mod ui;
mod update;

use std::sync::{Arc, Mutex};

/// Garante uma única cópia do app por sessão do Windows. Devolve `true` se já houver outra rodando.
/// O nome fica reservado enquanto este processo existir (o handle não é fechado de propósito).
fn another_instance_running() -> bool {
    use windows::{
        core::w,
        Win32::{
            Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
            System::Threading::CreateMutexW,
        },
    };
    unsafe {
        let _ = CreateMutexW(None, false, w!("Local\\SensoryxMainInstance"));
        GetLastError() == ERROR_ALREADY_EXISTS
    }
}

fn main() {
    if std::env::args().any(|a| a == "--settings") {
        settings_ui::run();
        return;
    }

    // Usado pelo instalador: cria a tarefa que abre o Sensoryx com o Windows.
    if std::env::args().any(|a| a == "--autostart") {
        autostart::set(true);
        return;
    }

    if std::env::args().any(|a| a == "--diag") {
        diag::run();
        return;
    }

    if std::env::args().any(|a| a == "--mouse") {
        // `--mouse` usa o receptor do Delux M900 Pro; `--mouse 1D57:FA73` escolhe outro aparelho.
        let (vid, pid) = std::env::args()
            .skip_while(|a| a != "--mouse")
            .nth(1)
            .and_then(|v| {
                let (a, b) = v.split_once(':')?;
                Some((u16::from_str_radix(a, 16).ok()?, u16::from_str_radix(b, 16).ok()?))
            })
            .unwrap_or((0x1D57, 0xFA73));
        diag::mouse_run(vid, pid, 45);
        return;
    }

    if std::env::args().any(|a| a == "--probe") {
        let ghub = ghub::read_once();
        println!("G HUB: {ghub:?}");
        let t = std::time::Instant::now();
        let scan = hidpp::scan_full(&[], ghub.as_deref().unwrap_or_default());
        println!("descoberta: {} dispositivo(s) em {:?}", scan.batteries.len(), t.elapsed());
        for b in &scan.batteries {
            println!("  {b:?}");
        }
        let t = std::time::Instant::now();
        let quick = hidpp::scan_quick(&scan.targets, &[]);
        println!("releitura sem o G HUB (só pela tensão), em {:?}:", t.elapsed());
        for p in &quick {
            println!("  {:?} respondeu={}", p.battery, p.answered);
        }
        let t = std::time::Instant::now();
        let found = genbat::read_all();
        println!("leitura genérica: {} dispositivo(s) em {:?}", found.len(), t.elapsed());
        return;
    }

    #[cfg(debug_assertions)]
    if std::env::args().any(|a| a == "--adc") {
        hidpp::debug_watch_adc(130);
        return;
    }

    #[cfg(debug_assertions)]
    if std::env::args().any(|a| a == "--listen") {
        hidpp::debug_listen(120);
        return;
    }

    #[cfg(debug_assertions)]
    if std::env::args().any(|a| a == "--cpu") {
        let dir = std::env::current_exe().unwrap().parent().unwrap().join("modules");
        cpu::diagnose(&dir);
        return;
    }

    if std::env::args().any(|a| a == "--fps") {
        println!("sessão ETW: {}", fps::start());
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            println!("todos={:?}  barra={:?}", fps::all_fps(), fps::foreground_fps());
        }
        fps::stop();
        return;
    }

    // `--demo` (só em debug): dados simulados para avaliar o visual sem precisar de um jogo. Pode rodar ao lado do app
    // instalado: não disputa a trava de cópia única nem a sessão de FPS dele.
    let demo = cfg!(debug_assertions) && std::env::args().any(|a| a == "--demo");

    // Já está rodando (por exemplo, ao abrir pelo atalho): em vez de criar outra cópia, mostra as configurações
    // da cópia em execução (se a janela já estiver aberta, ela vem para a frente) e encerra esta.
    if !demo && another_instance_running() {
        ui::open_settings();
        return;
    }

    let fps_ok = !demo && fps::start();
    if !demo {
        std::thread::spawn(autostart::repair);
    }

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_default();

    let sensors = sensors::watch(exe_dir.join("modules"));

    // Bateria dos periféricos: varredura em segundo plano (pode demorar se um dispositivo dormir).
    let batteries = Arc::new(Mutex::new(Vec::<hidpp::Battery>::new()));
    {
        let batteries = Arc::clone(&batteries);
        std::thread::spawn(move || {
            // O registro guarda a última leitura de cada aparelho: se ele desligar, a lista continua
            // com a última porcentagem, marcada como desligada (vermelho na barra).
            // Descoberta completa a cada 10 s (só testa posições ainda desconhecidas, com tempo curto) e, entre uma e
            // outra, releitura rápida a cada 2 s dos aparelhos conhecidos (inclusive os desligados). Quando o receptor
            // avisa que um aparelho ligou ou desligou, o app reage na hora.
            const FULL_EVERY: std::time::Duration = std::time::Duration::from_secs(10);
            let mut tracker = hidpp::Tracker::default();
            let mut targets = Vec::new();
            let mut last_full: Option<std::time::Instant> = None;
            // Avisos do receptor (aparelho ligou/desligou): reagem na hora, sem esperar a releitura.
            let (tx, rx) = std::sync::mpsc::channel();
            hidpp::watch_receivers(tx);
            // Porcentagem do G HUB para os aparelhos que só informam a tensão (ex.: G733).
            let use_ghub = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let ghub = ghub::watch(Arc::clone(&use_ghub));
            // Aparelhos de qualquer marca que informam a bateria pelo Windows (Bluetooth) ou pelo padrão HID:
            // leitura mais espaçada (a bateria muda devagar) e sem protocolo próprio.
            let mut generic = genbat::GenericTracker::default();
            let mut generic_list: Vec<hidpp::Battery> = Vec::new();
            let mut last_generic: Option<std::time::Instant> = None;
            let mut fast_until: Option<std::time::Instant> = None; // releitura mais frequente logo após ligar
            let mut publish_now = false; // publica o estado atual sem reler (depois de um aviso de desligar)
            // Só em debug: SENSORYX_LOG=<arquivo> registra, com hora, cada mudança do que o app publica.
            #[cfg(debug_assertions)]
            let log_path = std::env::var("SENSORYX_LOG").ok();
            #[cfg(debug_assertions)]
            let mut prev: Vec<(String, bool, bool, Option<u8>)> = Vec::new();
            loop {
                let mut list = if std::mem::take(&mut publish_now) {
                    tracker.refresh(Vec::new())
                } else if last_full.is_none_or(|t| t.elapsed() >= FULL_EVERY) {
                    let scan = hidpp::scan_full(&targets, &ghub.lock().unwrap().clone());
                    targets = scan.targets;
                    last_full = Some(std::time::Instant::now());
                    use_ghub.store(hidpp::any_voltage_only(&targets), std::sync::atomic::Ordering::Relaxed);
                    tracker.mark_missing(&targets);
                    tracker.update(scan.batteries)
                } else {
                    tracker.refresh(hidpp::scan_quick(&targets, &ghub.lock().unwrap().clone()))
                };
                if last_generic.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(30)) {
                    generic_list = generic.update(genbat::read_all());
                    last_generic = Some(std::time::Instant::now());
                }
                let extra = genbat::not_already_listed(&list, &generic_list);
                list.extend(extra);
                #[cfg(debug_assertions)]
                if let Some(p) = &log_path {
                    use std::io::Write;
                    let cur: Vec<_> = list.iter().map(|b| (b.name.clone(), b.online, b.charging, b.percent)).collect();
                    if cur != prev {
                        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
                        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
                            let _ = writeln!(f, "ms={ms} {cur:?}");
                        }
                        prev = cur;
                    }
                }
                *batteries.lock().unwrap() = list;
                let wait = if fast_until.is_some_and(|t| std::time::Instant::now() < t) {
                    std::time::Duration::from_millis(400)
                } else {
                    std::time::Duration::from_secs(2)
                };
                if let Ok(first) = rx.recv_timeout(wait) {
                    let mut events = vec![first];
                    while let Ok(e) = rx.try_recv() {
                        events.push(e);
                    }
                    for ev in events {
                        if ev.connected {
                            // Acabou de ligar: relê a cada 0,4 s por alguns segundos até ele responder.
                            fast_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(8));
                        } else {
                            for t in targets.iter().filter(|t| t.is_on_receiver_slot(ev.idx)) {
                                let (name, kind) = t.id();
                                tracker.mark_offline(name, kind);
                            }
                            publish_now = true;
                            // Pode ter sido ligado no cabo: aí ele sai do receptor e reaparece como aparelho USB.
                            last_full = None;
                        }
                    }
                }
            }
        });
    }

    let cpu_name = cpu::brand_name();
    let t0 = std::time::Instant::now();

    ui::run(settings::load(), move || {
        let s = sensors.lock().unwrap().clone();
        let g = s.gpu;
        let (fps_now, fps_desktop) = match if fps_ok { fps::foreground_fps() } else { None } {
            Some((f, desktop)) => (Some(f), desktop),
            None => (None, false),
        };
        let mut r = ui::Readings {
            cpu: s.cpu_temp,
            gpu: g.temp,
            fps: fps_now,
            fps_desktop,
            batteries: batteries.lock().unwrap().clone(),
            gpu_name: g.name,
            cpu_name: cpu_name.clone(),
            gpu_usage: g.usage,
            gpu_power_w: g.power_w,
            gpu_vram_mb: g.vram_used_mb,
            gpu_core_mhz: g.core_mhz,
            gpu_mem_mhz: g.mem_mhz,
            cpu_usage: s.cpu_usage,
            ram_mb: s.ram_mb,
        };
        if demo {
            let s = t0.elapsed().as_secs_f32();
            r.fps = Some((98.0 + 14.0 * (s * 0.7).sin() + 5.0 * (s * 2.3).sin()) as u32);
            r.gpu_usage = Some(96);
            r.gpu = Some(71);
            r.gpu_power_w = Some(156);
            r.gpu_vram_mb = Some(5369);
            r.gpu_core_mhz = Some(2610);
            r.gpu_mem_mhz = Some(14001);
            r.cpu = Some(78);
            r.cpu_usage = Some(34);
            // Mouse desligado (vermelho, última leitura), headset carregando (animação) e um teclado normal.
            r.fps_desktop = false;
            r.batteries = vec![
                hidpp::Battery { name: "Mouse".into(), kind: hidpp::Kind::Mouse, percent: Some(73), charging: false, online: false },
                hidpp::Battery { name: "G733".into(), kind: hidpp::Kind::Headset, percent: Some(87), charging: true, online: true },
                hidpp::Battery { name: "KB".into(), kind: hidpp::Kind::Keyboard, percent: Some(64), charging: false, online: true },
            ];
        }
        r
    });
    fps::stop();
}

