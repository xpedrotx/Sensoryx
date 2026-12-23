//! Janela sobreposta à barra de tarefas (alfa por pixel) + ícone na bandeja.
//! Tudo em GDI/Win32 puro: sem framework de UI, sem threads extras.

use std::{cell::RefCell, ffi::c_void, mem::size_of};
use crate::panel::{BarItem, MetricIcon};
use crate::settings::{Corner, Settings};

type BarItemLine = Vec<BarItem>;
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, Registry::*},
        UI::{Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};

/// Leituras mais recentes dos sensores (`None` = indisponível).
#[derive(Default, Clone)]
pub struct Readings {
    pub cpu: Option<u32>,
    pub gpu: Option<u32>,
    pub fps: Option<u32>,
    /// `true` quando o FPS é o do desktop (nenhum app em primeiro plano está desenhando quadros).
    pub fps_desktop: bool,
    pub batteries: Vec<crate::hidpp::Battery>,
    // Detalhes usados só pelo painel de benchmark.
    pub gpu_name: String,
    pub cpu_name: String,
    pub gpu_usage: Option<u32>,
    pub gpu_power_w: Option<u32>,
    pub gpu_vram_mb: Option<u32>,
    pub gpu_core_mhz: Option<u32>,
    pub gpu_mem_mhz: Option<u32>,
    pub cpu_usage: Option<u32>,
    pub ram_mb: Option<u32>,
}

const WM_TRAY: u32 = WM_APP + 1;
const TIMER_ID: usize = 1;
/// Animação de "carregando": só redesenha enquanto algum aparelho estiver carregando.
const ANIM_TIMER: usize = 2;
/// Vigia a ordem das janelas: a barra de tarefas também é topmost e sobe ao abrir um app ou a
/// bandeja oculta, cobrindo o widget. Este timer o traz de volta em até ~40 ms.
const ZORDER_TIMER: usize = 3;
const CMD_EXIT: usize = 1;
const CMD_SETTINGS: usize = 2;
const HOTKEY_ID: i32 = 1;

struct App {
    sample: Box<dyn FnMut() -> Readings>,
    settings: Settings,
    taskbar_created: u32,
    tray_text: Option<String>,
    tray_added: bool,
    panel: HWND,
    panel_visible: bool,
    last: Readings,
    /// Últimos ~60 s de FPS, para o gráfico do painel.
    fps_hist: Vec<u32>,
    /// Data do `settings.ini` na última leitura (para recarregar quando a tela de configurações grava).
    settings_mtime: Option<std::time::SystemTime>,
    /// Instante de início, base do tempo das animações.
    t0: std::time::Instant,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// Janela do widget da barra, para o callback de eventos de ordem das janelas.
    static BAR_HWND: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    /// Modo avançado: janela do widget como filha da barra de tarefas (0 = não há).
    static EMB: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    /// O Windows recusou o modo avançado: não insiste, usa o modo normal.
    static EMB_FAILED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A janela do modo normal tem algo para mostrar (falso no modo avançado, que usa a outra janela).
    static BAR_WANTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Desde quando a barra de tarefas está coberta por outra janela.
    static TASKBAR_COVERED_SINCE: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

unsafe extern "system" fn zorder_event(_hook: HWINEVENTHOOK, _event: u32, _hwnd: HWND, _id_object: i32, _id_child: i32, _thread: u32, _time: u32) {
    let h = BAR_HWND.with(|b| b.get());
    if h != 0 {
        keep_above_taskbar(HWND(h as *mut c_void));
    }
}

pub fn run(settings: Settings, sample: impl FnMut() -> Readings + 'static) {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let hmod = GetModuleHandleW(None).unwrap();
        let hinst = HINSTANCE(hmod.0);

        let class = w!("SensoryxOverlay");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            w!("Sensoryx"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(hinst),
            None,
        )
        .unwrap();

        // Janela do painel de benchmark: transparente ao mouse e sem roubar o foco do jogo.
        let panel = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            class,
            w!("Sensoryx Benchmark"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(hinst),
            None,
        )
        .unwrap();

        // Atalho global: não injeta nada no jogo, só recebe a tecla do sistema.
        let hotkey_ok = RegisterHotKey(
            Some(hwnd),
            HOTKEY_ID,
            HOT_KEY_MODIFIERS(settings.hotkey_mods | MOD_NOREPEAT.0),
            settings.hotkey_vk,
        )
        .is_ok();
        #[cfg(debug_assertions)]
        eprintln!("atalho {} registrado: {hotkey_ok}", settings.hotkey);
        let _ = hotkey_ok;

        APP.with(|a| {
            *a.borrow_mut() = Some(App {
                sample: Box::new(sample),
                settings,
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
                tray_text: None,
                tray_added: false,
                panel,
                panel_visible: false,
                last: Readings::default(),
                fps_hist: Vec::new(),
                settings_mtime: crate::settings::mtime(),
                t0: std::time::Instant::now(),
            })
        });

        tick(hwnd);
        SetTimer(Some(hwnd), TIMER_ID, 1000, None);
        SetTimer(Some(hwnd), ANIM_TIMER, 250, None);
        SetTimer(Some(hwnd), ZORDER_TIMER, 40, None); // reserva, caso um evento não chegue
        BAR_HWND.with(|b| b.set(hwnd.0 as isize));
        // O Windows avisa na hora em que a ordem das janelas muda (app em primeiro plano, janela
        // mostrada/escondida/reordenada): o widget volta ao topo sem esperar o timer.
        let _ = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(zorder_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        let _ = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_REORDER, None, Some(zorder_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wp.0 == ANIM_TIMER {
                anim_tick(hwnd);
            } else if wp.0 == ZORDER_TIMER {
                keep_above_taskbar(hwnd);
            } else {
                tick(hwnd);
            }
            LRESULT(0)
        }
        WM_HOTKEY if wp.0 as i32 == HOTKEY_ID => {
            toggle_panel(hwnd);
            LRESULT(0)
        }
        WM_TRAY if lp.0 as u32 == WM_RBUTTONUP || lp.0 as u32 == WM_CONTEXTMENU => {
            show_menu(hwnd);
            LRESULT(0)
        }
        WM_TRAY if lp.0 as u32 == WM_LBUTTONUP => {
            open_settings();
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            // No modo avançado o clique chega na janela filha; o menu é sempre da janela principal.
            let main = BAR_HWND.with(|b| b.get());
            show_menu(if main != 0 { HWND(main as *mut c_void) } else { hwnd });
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // A janela filha some se o Explorer for fechado: isso não pode encerrar o app.
        WM_DESTROY if hwnd.0 as isize != BAR_HWND.with(|b| b.get()) => DefWindowProcW(hwnd, msg, wp, lp),
        WM_DESTROY => {
            let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
            let nid = tray_data(hwnd, None, "");
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => {
            // Explorer reiniciou: o ícone da bandeja some e precisa ser recriado.
            let recreate = APP.with(|a| {
                a.try_borrow_mut().ok().and_then(|mut g| {
                    g.as_mut().filter(|app| app.taskbar_created == msg).map(|app| {
                        app.tray_added = false;
                        app.tray_text = None;
                    })
                })
            });
            if recreate.is_some() {
                tick(hwnd);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }
}

unsafe fn show_menu(hwnd: HWND) {
    let menu = CreatePopupMenu().unwrap();
    let _ = AppendMenuW(menu, MF_STRING, CMD_SETTINGS, w!("Configurações"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, w!("Sair do Sensoryx"));
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, None, hwnd, None);
    let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
    let _ = DestroyMenu(menu);
    match cmd.0 as usize {
        CMD_EXIT => {
            let _ = DestroyWindow(hwnd);
        }
        CMD_SETTINGS => open_settings(),
        _ => {}
    }
}

/// Abre a tela de configurações em outro processo (herda a elevação, então não pede UAC).
pub fn open_settings() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--settings").spawn();
    }
}

fn temp(v: Option<u32>, s: &Settings) -> String {
    v.map_or("--".into(), |t| format!("{}{}", s.temp(t), s.unit()))
}

unsafe fn tick(hwnd: HWND) {
    let Some((r, tray_added, last_text, cfg, anim)) = APP.with(|a| {
        let mut g = a.try_borrow_mut().ok()?;
        let app = g.as_mut()?;

        // A tela de configurações gravou o arquivo? Recarrega e reaplica o atalho. Se ele estiver ocupado agora, ficam
        // as configurações atuais e a leitura é refeita no próximo segundo.
        let m = crate::settings::mtime();
        if m != app.settings_mtime {
            if let Some(new) = crate::settings::read() {
                app.settings_mtime = m;
                if (new.hotkey_mods, new.hotkey_vk) != (app.settings.hotkey_mods, app.settings.hotkey_vk) {
                    let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
                    let _ = RegisterHotKey(Some(hwnd), HOTKEY_ID, HOT_KEY_MODIFIERS(new.hotkey_mods | MOD_NOREPEAT.0), new.hotkey_vk);
                }
                app.settings = new;
                app.tray_text = None; // força redesenhar o ícone (unidade de temperatura)
            }
        }

        let r = (app.sample)();
        app.last = r.clone();
        match r.fps {
            Some(f) if !r.fps_desktop => {
                app.fps_hist.push(f);
                if app.fps_hist.len() > 60 {
                    app.fps_hist.remove(0);
                }
            }
            _ => app.fps_hist.clear(), // sem jogo em primeiro plano: reinicia o gráfico
        }
        Some((r, app.tray_added, app.tray_text.clone(), app.settings.clone(), app.t0.elapsed().as_secs_f32()))
    }) else {
        return;
    };

    draw_bar(hwnd, &r, &cfg, anim);
    refresh_panel();

    // Ícone da bandeja: o logo do Sensoryx. As temperaturas ficam na dica (ao passar o mouse).
    let tip = format!("Sensoryx\nCPU {} · GPU {}", temp(r.cpu, &cfg), temp(r.gpu, &cfg));
    if !tray_added || last_text.as_deref() != Some(&tip) {
        if let Some(icon) = tray_logo() {
            let nid = tray_data(hwnd, Some(icon), &tip);
            let ok = Shell_NotifyIconW(if tray_added { NIM_MODIFY } else { NIM_ADD }, &nid).as_bool();
            let _ = DestroyIcon(icon);
            APP.with(|a| {
                if let Ok(mut g) = a.try_borrow_mut() {
                    if let Some(app) = g.as_mut() {
                        app.tray_added = ok;
                        app.tray_text = Some(tip);
                    }
                }
            });
        }
    }
}

/// Logo do Sensoryx (recurso de ícone 1 do executável) no tamanho de ícone pequeno do sistema.
unsafe fn tray_logo() -> Option<HICON> {
    let hinst = HINSTANCE(GetModuleHandleW(None).ok()?.0);
    let px = GetSystemMetrics(SM_CXSMICON).max(16);
    let h = LoadImageW(Some(hinst), PCWSTR(1 as *const u16), IMAGE_ICON, px, px, LR_DEFAULTCOLOR).ok()?;
    Some(HICON(h.0))
}

/// Monta as linhas da barra conforme o que o usuário escolheu mostrar.
fn bar_lines(r: &Readings, cfg: &Settings) -> Vec<Vec<BarItem>> {
    let metric = |icon: MetricIcon, word: &str, v: Option<u32>| {
        if cfg.bar_icons {
            BarItem::Metric { icon, text: temp(v, cfg) }
        } else {
            BarItem::Text(format!("{word} {}", temp(v, cfg)))
        }
    };
    let mut line1 = Vec::new();
    if cfg.bar_cpu {
        line1.push(metric(MetricIcon::Cpu, "CPU", r.cpu));
    }
    if cfg.bar_gpu {
        line1.push(metric(MetricIcon::Gpu, "GPU", r.gpu));
    }
    let mut line2 = Vec::new();
    if cfg.bar_fps {
        line2.push(BarItem::Text(match r.fps {
            // Sem app desenhando: taxa de atualização da tela, com a unidade certa (não é FPS de jogo).
            Some(hz) if r.fps_desktop => format!("{hz} Hz"),
            Some(f) => format!("FPS {f}"),
            None => "FPS --".to_string(),
        }));
    }
    if cfg.bar_devices {
        // Periféricos: ícone + porcentagem. Desligado = vermelho com a última leitura.
        for b in &r.batteries {
            line2.push(BarItem::Device {
                kind: b.kind,
                percent: b.percent.map(|p| p as u32),
                charging: b.charging,
                online: b.online,
            });
        }
    }
    [line1, line2].into_iter().filter(|l| !l.is_empty()).collect()
}

/// Desenha a janela da barra de tarefas.
unsafe fn draw_bar(hwnd: HWND, r: &Readings, cfg: &Settings, anim: f32) {
    let lines = bar_lines(r, cfg);
    // Modo avançado (se ligado e aceito pelo Windows): desenha na janela filha da barra. Numa barra vertical o widget
    // não cabe dentro dela.
    let emb = if cfg.bar_embed && !is_vertical(taskbar().bar) {
        embedded_window()
    } else {
        release_embedded();
        None
    };
    let (target, embedded) = match emb {
        Some(e) => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            (e, true)
        }
        None => (hwnd, false),
    };
    BAR_WANTED.with(|w| w.set(!embedded && !lines.is_empty()));
    if lines.is_empty() {
        let _ = ShowWindow(target, SW_HIDE);
        return;
    }
    present_overlay(target, &lines, !taskbar_is_light(), anim, embedded);
    if embedded {
        let _ = ShowWindow(target, SW_SHOWNOACTIVATE);
    } else {
        keep_above_taskbar(target); // é quem mostra a janela, ou a esconde se houver um app em tela cheia
    }
}

/// Janela do widget como filha da barra de tarefas; a cria se preciso. `None` = o Windows recusou
/// (ou não há barra): o chamador usa o modo normal.
unsafe fn embedded_window() -> Option<HWND> {
    if EMB_FAILED.with(|f| f.get()) {
        return None;
    }
    let tray = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
    let cur = EMB.with(|e| e.get());
    if cur != 0 {
        let h = HWND(cur as *mut c_void);
        if IsWindow(Some(h)).as_bool() && GetParent(h).ok() == Some(tray) {
            return Some(h);
        }
        // O Explorer reiniciou (barra nova) ou a janela se perdeu: refaz.
        EMB.with(|e| e.set(0));
        if IsWindow(Some(h)).as_bool() {
            let _ = DestroyWindow(h);
        }
    }
    let hinst = HINSTANCE(GetModuleHandleW(None).ok()?.0);
    let created = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_NOACTIVATE,
        w!("SensoryxOverlay"),
        w!("Sensoryx Barra"),
        WS_CHILD | WS_CLIPSIBLINGS,
        0,
        0,
        1,
        1,
        Some(tray),
        None,
        Some(hinst),
        None,
    );
    match created {
        Ok(h) if GetParent(h).ok() == Some(tray) => {
            EMB.with(|e| e.set(h.0 as isize));
            Some(h)
        }
        Ok(h) => {
            let _ = DestroyWindow(h);
            EMB_FAILED.with(|f| f.set(true));
            None
        }
        Err(_) => {
            EMB_FAILED.with(|f| f.set(true));
            None
        }
    }
}

/// Desliga o modo avançado: destrói a janela filha e libera nova tentativa na próxima vez.
unsafe fn release_embedded() {
    EMB_FAILED.with(|f| f.set(false));
    let cur = EMB.with(|e| e.replace(0));
    if cur != 0 {
        let h = HWND(cur as *mut c_void);
        if IsWindow(Some(h)).as_bool() {
            let _ = DestroyWindow(h);
        }
    }
}

/// Quadro da animação (a cada 250 ms): só redesenha se algum aparelho estiver carregando.
unsafe fn anim_tick(hwnd: HWND) {
    let Some((r, cfg, anim, panel_visible)) = APP.with(|a| {
        let g = a.try_borrow().ok()?;
        let app = g.as_ref()?;
        let charging = app.last.batteries.iter().any(|b| b.charging && b.online);
        charging.then(|| (app.last.clone(), app.settings.clone(), app.t0.elapsed().as_secs_f32(), app.panel_visible))
    }) else {
        return;
    };
    if cfg.bar_devices {
        draw_bar(hwnd, &r, &cfg, anim);
    }
    if panel_visible && cfg.panel_devices {
        refresh_panel();
    }
}

unsafe fn tray_data(hwnd: HWND, icon: Option<HICON>, tip: &str) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_TIP | if icon.is_some() { NIF_ICON } else { NIF_MESSAGE },
        uCallbackMessage: WM_TRAY,
        hIcon: icon.unwrap_or_default(),
        ..Default::default()
    };
    for (i, c) in tip.encode_utf16().take(127).enumerate() {
        nid.szTip[i] = c;
    }
    nid
}

/// `true` se a barra de tarefas está no tema claro.
fn taskbar_is_light() -> bool {
    let mut v: u32 = 0;
    let mut size = size_of::<u32>() as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    r.is_ok() && v == 1
}

/// Onde está a barra de tarefas.
struct Taskbar {
    /// `None` = não há barra (o Explorer está reiniciando): `bar` é onde ela costuma ficar.
    window: Option<HWND>,
    bar: RECT,
    /// Área de notificação (relógio e ícones).
    notify: Option<RECT>,
    /// Monitor onde a barra está.
    screen: RECT,
}

unsafe fn taskbar() -> Taskbar {
    let rect = |h: HWND| {
        let mut r = RECT::default();
        GetWindowRect(h, &mut r).is_ok().then_some(r)
    };
    let found = FindWindowW(w!("Shell_TrayWnd"), None).ok().and_then(|h| Some((h, rect(h)?)));
    let Some((window, bar)) = found else {
        let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        return Taskbar { window: None, bar: RECT { left: 0, top: h - 48, right: w, bottom: h }, notify: None, screen: RECT { left: 0, top: 0, right: w, bottom: h } };
    };
    let notify = FindWindowExW(Some(window), None, w!("TrayNotifyWnd"), None).ok().and_then(rect);
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let screen = if GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY), &mut mi).as_bool() { mi.rcMonitor } else { bar };
    Taskbar { window: Some(window), bar, notify, screen }
}

/// Barra de tarefas na lateral da tela (possível até o Windows 10).
fn is_vertical(bar: RECT) -> bool {
    bar.bottom - bar.top > bar.right - bar.left
}

/// Tamanho da letra: acompanha a altura da barra, sem crescer demais numa barra alargada pelo usuário.
fn font_size(bar: RECT, dpi: u32) -> i32 {
    let thickness = (bar.bottom - bar.top).min(bar.right - bar.left).min(72 * dpi.max(96) as i32 / 96);
    (thickness * 27 / 100).max(11)
}

/// Canto superior esquerdo do widget: ao lado da área de notificação e centralizado na barra. Com a barra na vertical
/// ele fica do lado de fora, embaixo.
fn widget_position(t: &Taskbar, w: i32, h: i32) -> (i32, i32) {
    const GAP: i32 = 8;
    let bar = t.bar;
    if is_vertical(bar) {
        let x = if bar.left <= t.screen.left { bar.right + GAP } else { bar.left - w - GAP };
        return (x, bar.bottom - h - GAP);
    }
    let right = t.notify.filter(|n| n.left > bar.left).map_or(bar.right, |n| n.left) - GAP;
    (right - w, bar.top + (bar.bottom - bar.top - h) / 2)
}

unsafe fn present_overlay(hwnd: HWND, lines: &[BarItemLine], light_text: bool, anim: f32, embedded: bool) {
    let t = taskbar();
    let Some(canvas) = crate::panel::render_bar(lines, font_size(t.bar, GetDpiForSystem()), light_text, anim) else { return };
    let (x, y) = widget_position(&t, canvas.w, canvas.h);
    let mut pt = POINT { x, y };
    if let (true, Some(bar)) = (embedded, t.window) {
        // Janela filha: a posição é relativa à área cliente da barra.
        let _ = ScreenToClient(bar, &mut pt);
    }
    blit_layered(hwnd, &canvas, pt.x, pt.y);
}

/// Quanto tempo a barra precisa ficar coberta para o widget sair junto (para ele não piscar se ela só trocar de lugar
/// por um instante).
const FULL_SCREEN_DELAY: std::time::Duration = std::time::Duration::from_millis(150);

/// `true` quando um app em tela cheia (jogo, vídeo) está cobrindo a barra de tarefas. O Windows tira a barra do topo, e
/// o widget do modo normal precisa sair junto, senão ficaria sozinho por cima do jogo.
unsafe fn taskbar_covered() -> bool {
    let Ok(tray) = FindWindowW(w!("Shell_TrayWnd"), None) else { return false };
    if GetWindowLongW(tray, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 || is_in_sight(tray) {
        TASKBAR_COVERED_SINCE.with(|t| t.set(None));
        return false;
    }
    let since = TASKBAR_COVERED_SINCE.with(|t| {
        let since = t.get().unwrap_or_else(std::time::Instant::now);
        t.set(Some(since));
        since
    });
    since.elapsed() >= FULL_SCREEN_DELAY
}

/// A barra está à vista, perto do relógio? Fora do topo ela pode continuar aparecendo (por exemplo, com o jogo em outro
/// monitor), e aí o widget também fica.
unsafe fn is_in_sight(tray: HWND) -> bool {
    let t = taskbar();
    let r = t.notify.unwrap_or(t.bar);
    let shown = WindowFromPoint(POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 });
    !shown.0.is_null() && GetAncestor(shown, GA_ROOT) == tray
}

/// Mantém o widget visível junto com a barra de tarefas: se ela ficou acima dele na ordem das janelas, devolve o widget
/// ao topo; se um app em tela cheia cobriu a barra, esconde o widget até ela voltar.
/// Só mexe na ordem quando preciso (sem disputar a posição com a barra a cada quadro).
unsafe fn keep_above_taskbar(hwnd: HWND) {
    // Modo avançado: a janela é filha da barra; só garante que fique acima das irmãs (a camada
    // XAML da barra do Windows 11 também é uma janela filha).
    let emb = EMB.with(|e| e.get());
    if emb != 0 {
        let e = HWND(emb as *mut c_void);
        if IsWindow(Some(e)).as_bool() {
            if !GetWindow(e, GW_HWNDPREV).unwrap_or_default().0.is_null() {
                let _ = SetWindowPos(e, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            return;
        }
    }
    if !BAR_WANTED.with(|w| w.get()) {
        return;
    }
    let visible = IsWindowVisible(hwnd).as_bool();
    if taskbar_covered() {
        if visible {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        return;
    }
    if !visible {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    let Ok(tray) = FindWindowW(w!("Shell_TrayWnd"), None) else { return };
    let mut h = GetWindow(hwnd, GW_HWNDPREV).unwrap_or_default();
    for _ in 0..512 {
        if h.0.is_null() {
            return; // já está no topo: nada a fazer
        }
        if h == tray {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            return;
        }
        h = GetWindow(h, GW_HWNDPREV).unwrap_or_default();
    }
}

/// Mostra o bitmap (alfa por pixel) na janela em camadas, na posição dada.
unsafe fn blit_layered(hwnd: HWND, canvas: &Canvas, x: i32, y: i32) {
    let screen = GetDC(None);
    let pt = POINT { x, y };
    let size = SIZE { cx: canvas.w, cy: canvas.h };
    let src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    let _ = UpdateLayeredWindow(
        hwnd,
        Some(screen),
        Some(&pt as *const POINT),
        Some(&size as *const SIZE),
        Some(canvas.dc),
        Some(&src as *const POINT),
        COLORREF(0),
        Some(&blend as *const BLENDFUNCTION),
        ULW_ALPHA,
    );
    ReleaseDC(None, screen);
}

// ---------------------------------------------------------------- painel de benchmark

/// Alterna o painel (atalho global).
unsafe fn toggle_panel(hwnd: HWND) {
    let now_visible = APP.with(|a| {
        let mut g = a.try_borrow_mut().ok()?;
        let app = g.as_mut()?;
        app.panel_visible = !app.panel_visible;
        if !app.panel_visible {
            let _ = ShowWindow(app.panel, SW_HIDE);
        }
        Some(app.panel_visible)
    });
    if now_visible == Some(true) {
        refresh_panel();
    }
    let _ = hwnd;
}

/// Redesenha e posiciona o painel de benchmark (se estiver visível).
fn refresh_panel() {
    let Some((panel, settings, last, hist, anim)) = APP.with(|a| {
        let g = a.try_borrow().ok()?;
        let app = g.as_ref()?;
        app.panel_visible
            .then(|| (app.panel, app.settings.clone(), app.last.clone(), app.fps_hist.clone(), app.t0.elapsed().as_secs_f32()))
    }) else {
        return;
    };
    unsafe {
        let dpi = GetDpiForSystem().max(96) as f32;
        let scale = dpi / 96.0 * settings.overlay_scale as f32 / 100.0;
        let Some(canvas) = crate::panel::render(&crate::panel::model(&last, &hist, &settings), scale, settings.overlay_opacity, anim) else {
            return;
        };

        // Monitor onde está o jogo (janela em primeiro plano).
        let mon = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let rc = if GetMonitorInfoW(mon, &mut mi).as_bool() { mi.rcMonitor } else { RECT { left: 0, top: 0, right: 1920, bottom: 1080 } };
        let margin = (20.0 * scale) as i32;
        let x = match settings.overlay_corner {
            Corner::TopLeft | Corner::BottomLeft => rc.left + margin,
            Corner::TopRight | Corner::BottomRight => rc.right - canvas.w - margin,
        };
        let y = match settings.overlay_corner {
            Corner::TopLeft | Corner::TopRight => rc.top + margin,
            Corner::BottomLeft | Corner::BottomRight => rc.bottom - canvas.h - margin,
        };
        blit_layered(panel, &canvas, x, y);
        let _ = SetWindowPos(panel, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        let _ = ShowWindow(panel, SW_SHOWNOACTIVATE);
    }
}

/// Bitmap 32 bpp em memória onde o texto é desenhado com GDI e depois convertido em alfa.
pub(crate) struct Canvas {
    pub(crate) dc: HDC,
    pub(crate) bmp: HBITMAP,
    pub(crate) old: HGDIOBJ,
    pub(crate) w: i32,
    pub(crate) h: i32,
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: RECT = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };

    fn bar(left: i32, top: i32, right: i32, bottom: i32, notify: Option<RECT>) -> Taskbar {
        Taskbar { window: None, bar: RECT { left, top, right, bottom }, notify, screen: SCREEN }
    }

    #[test]
    fn widget_sits_beside_the_notification_area() {
        let t = bar(0, 1032, 1920, 1080, Some(RECT { left: 1710, top: 1032, right: 1920, bottom: 1080 }));
        assert_eq!(widget_position(&t, 163, 32), (1710 - 8 - 163, 1040));
        assert_eq!(font_size(t.bar, 96), 12);
        assert!(!is_vertical(t.bar));
        // Sem a área de notificação (Explorer reiniciando): no canto da barra.
        assert_eq!(widget_position(&bar(0, 1032, 1920, 1080, None), 163, 32), (1920 - 8 - 163, 1040));
    }

    #[test]
    fn vertical_taskbar_keeps_the_widget_small_and_on_screen() {
        for (t, left_side) in [(bar(0, 0, 62, 1080, None), true), (bar(1858, 0, 1920, 1080, None), false)] {
            assert!(is_vertical(t.bar));
            assert_eq!(font_size(t.bar, 96), 16);
            let (x, y) = widget_position(&t, 200, 40);
            assert_eq!(x, if left_side { 70 } else { 1650 });
            assert!(y > 0 && y + 40 < 1080);
        }
        // Alargada pelo usuário: a letra não cresce sem limite.
        assert_eq!(font_size(bar(0, 0, 400, 1080, None).bar, 96), 19);
    }
}
