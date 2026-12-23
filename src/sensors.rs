//! Sensores de CPU, placa de vídeo e memória, lidos numa thread própria: uma leitura lenta do driver nunca trava a
//! barra de tarefas nem o painel.

use crate::{cpu, gpu, sys};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Intervalo entre leituras.
const EVERY: Duration = Duration::from_secs(1);
/// Espera entre tentativas de abrir um sensor (logo depois do login o driver ainda pode não estar pronto).
const RETRY_EVERY: Duration = Duration::from_secs(20);
/// Leituras seguidas sem valor até reabrir um sensor que funcionava (o driver de vídeo reiniciou ou foi atualizado).
const LOST_AFTER: u32 = 10;

/// Últimas leituras (`None` = indisponível).
#[derive(Default, Clone)]
pub struct Snapshot {
    pub cpu_temp: Option<u32>,
    pub cpu_usage: Option<u32>,
    pub ram_mb: Option<u32>,
    pub gpu: gpu::GpuStats,
}

/// Começa a ler os sensores. `modules_dir` é a pasta dos módulos do PawnIO.
pub fn watch(modules_dir: PathBuf) -> Arc<Mutex<Snapshot>> {
    let shared = Arc::<Mutex<Snapshot>>::default();
    let out = Arc::clone(&shared);
    std::thread::spawn(move || {
        let mut cpu = Source::new(move || match cpu::Cpu::open(&modules_dir) {
            Ok(c) => Some(c),
            Err(e) => {
                #[cfg(debug_assertions)]
                eprintln!("CPU: {e}");
                let _ = e;
                None
            }
        });
        let mut gpu = Source::new(gpu::Gpu::open);
        let mut load = sys::CpuLoad::default();
        loop {
            let t = Instant::now();
            let cpu_temp = cpu.read(t, |c| c.temperature(), Option::is_some);
            let gpu = gpu.read(t, |g| g.stats(), |s| s.temp.is_some());
            let now = Snapshot { cpu_temp, cpu_usage: load.usage(), ram_mb: sys::ram_used_mb(), gpu };
            if let Ok(mut s) = out.lock() {
                *s = now;
            }
            std::thread::sleep(EVERY.saturating_sub(t.elapsed()));
        }
    });
    shared
}

/// Sensor que pode demorar a ficar pronto ou parar de funcionar: é aberto quando der e reaberto se for perdido.
struct Source<T> {
    open: Box<dyn FnMut() -> Option<T>>,
    current: Option<T>,
    next_try: Option<Instant>,
    /// Já deu uma leitura boa. Quem nunca deu (uma placa que não informa a temperatura) não é reaberto à toa.
    worked: bool,
    failures: u32,
}

impl<T> Source<T> {
    fn new(open: impl FnMut() -> Option<T> + 'static) -> Self {
        Self { open: Box::new(open), current: None, next_try: None, worked: false, failures: 0 }
    }

    fn read<R: Default>(&mut self, now: Instant, read: impl FnOnce(&T) -> R, good: impl FnOnce(&R) -> bool) -> R {
        if self.current.is_none() {
            if self.next_try.is_some_and(|t| now < t) {
                return R::default();
            }
            self.next_try = Some(now + RETRY_EVERY);
            self.current = (self.open)();
            self.failures = 0;
        }
        let Some(sensor) = &self.current else { return R::default() };
        let r = read(sensor);
        if good(&r) {
            self.worked = true;
            self.failures = 0;
        } else if self.worked {
            self.failures += 1;
            if self.failures >= LOST_AFTER {
                self.current = None;
                self.next_try = None;
            }
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    /// Sensor falso: `ready` diz se abre; `value` é a leitura; conta quantas vezes foi aberto.
    struct Fake {
        ready: Rc<Cell<bool>>,
        value: Rc<Cell<Option<u32>>>,
        opened: Rc<Cell<u32>>,
        source: Source<Rc<Cell<Option<u32>>>>,
        t0: Instant,
    }

    impl Fake {
        fn new(ready: bool, value: Option<u32>) -> Self {
            let (ready, value, opened) = (Rc::new(Cell::new(ready)), Rc::new(Cell::new(value)), Rc::new(Cell::new(0)));
            let (r, v, o) = (Rc::clone(&ready), Rc::clone(&value), Rc::clone(&opened));
            let source = Source::new(move || {
                o.set(o.get() + 1);
                r.get().then(|| Rc::clone(&v))
            });
            Self { ready, value, opened, source, t0: Instant::now() }
        }

        fn read_at(&mut self, second: u64) -> Option<u32> {
            self.source.read(self.t0 + Duration::from_secs(second), |v| v.get(), Option::is_some)
        }
    }

    #[test]
    fn sensor_not_ready_at_logon_is_retried_until_it_opens() {
        let mut f = Fake::new(false, Some(40));
        for s in 0..20 {
            assert_eq!(f.read_at(s), None);
        }
        assert_eq!(f.opened.get(), 1); // não insiste a cada segundo
        f.ready.set(true);
        assert_eq!(f.read_at(20), Some(40));
    }

    #[test]
    fn sensor_lost_after_a_driver_reset_is_reopened() {
        let mut f = Fake::new(true, Some(40));
        assert_eq!(f.read_at(0), Some(40));
        f.value.set(None);
        for s in 1..=u64::from(LOST_AFTER) {
            assert_eq!(f.read_at(s), None);
        }
        f.value.set(Some(41));
        assert_eq!(f.read_at(u64::from(LOST_AFTER) + 1), Some(41));
        assert_eq!(f.opened.get(), 2);
    }

    #[test]
    fn a_short_gap_or_a_sensor_that_never_worked_is_not_reopened() {
        let mut f = Fake::new(true, Some(40));
        f.read_at(0);
        f.value.set(None);
        f.read_at(1);
        f.value.set(Some(42));
        assert_eq!(f.read_at(2), Some(42));
        assert_eq!(f.opened.get(), 1);

        let mut never = Fake::new(true, None);
        for s in 0..100 {
            never.read_at(s);
        }
        assert_eq!(never.opened.get(), 1);
    }
}
