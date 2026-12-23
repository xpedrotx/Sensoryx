//! Sensores da GPU NVIDIA via NVML (nvml.dll vem com o driver; carregada dinamicamente,
//! então o app continua funcionando em PCs sem NVIDIA).

use libloading::Library;
use std::ffi::c_void;
use windows::{
    core::{w, PCWSTR},
    Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W,
        PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
    },
};

type NvmlReturn = i32;
type Handle = *mut c_void;

#[repr(C)]
#[derive(Default)]
struct Utilization {
    gpu: u32,
    memory: u32,
}

#[repr(C)]
#[derive(Default)]
struct MemoryInfo {
    total: u64,
    free: u64,
    used: u64,
}

type FnIdxHandle = unsafe extern "C" fn(u32, *mut Handle) -> NvmlReturn;
type FnU32 = unsafe extern "C" fn(Handle, *mut u32) -> NvmlReturn;
type FnU32Kind = unsafe extern "C" fn(Handle, u32, *mut u32) -> NvmlReturn;

/// Leituras instantâneas da GPU (`None` = a placa/driver não informa).
#[derive(Default, Clone)]
pub struct GpuStats {
    pub name: String,
    pub temp: Option<u32>,
    pub usage: Option<u32>,
    pub power_w: Option<u32>,
    pub vram_used_mb: Option<u32>,
    pub core_mhz: Option<u32>,
    pub mem_mhz: Option<u32>,
}

pub struct NvmlGpu {
    _lib: Library,
    device: Handle,
    name: String,
    get_temp: FnU32Kind,
    get_clock: Option<FnU32Kind>,
    get_power: Option<FnU32>,
    get_util: Option<unsafe extern "C" fn(Handle, *mut Utilization) -> NvmlReturn>,
    get_mem: Option<unsafe extern "C" fn(Handle, *mut MemoryInfo) -> NvmlReturn>,
    shutdown: unsafe extern "C" fn() -> NvmlReturn,
}

unsafe fn sym<T: Copy>(lib: &Library, name: &[u8]) -> Option<T> {
    lib.get::<T>(name).ok().map(|s| *s)
}

impl NvmlGpu {
    pub fn open() -> Option<Self> {
        unsafe {
            let lib = ["nvml.dll", r"C:\Program Files\NVIDIA Corporation\NVSMI\nvml.dll"]
                .iter()
                .find_map(|p| Library::new(p).ok())?;

            let init: unsafe extern "C" fn() -> NvmlReturn = sym(&lib, b"nvmlInit_v2\0")?;
            let get_handle: FnIdxHandle = sym(&lib, b"nvmlDeviceGetHandleByIndex_v2\0")?;
            let get_temp: FnU32Kind = sym(&lib, b"nvmlDeviceGetTemperature\0")?;
            let shutdown: unsafe extern "C" fn() -> NvmlReturn = sym(&lib, b"nvmlShutdown\0")?;
            let get_name: Option<unsafe extern "C" fn(Handle, *mut u8, u32) -> NvmlReturn> = sym(&lib, b"nvmlDeviceGetName\0");
            let get_clock: Option<FnU32Kind> = sym(&lib, b"nvmlDeviceGetClockInfo\0");
            let get_power: Option<FnU32> = sym(&lib, b"nvmlDeviceGetPowerUsage\0");
            let get_util = sym(&lib, b"nvmlDeviceGetUtilizationRates\0");
            let get_mem = sym(&lib, b"nvmlDeviceGetMemoryInfo\0");

            if init() != 0 {
                return None;
            }
            let mut device: Handle = std::ptr::null_mut();
            if get_handle(0, &mut device) != 0 {
                shutdown();
                return None;
            }
            let mut name = String::new();
            if let Some(f) = get_name {
                let mut buf = [0u8; 96];
                if f(device, buf.as_mut_ptr(), buf.len() as u32) == 0 {
                    let n = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
                    name = String::from_utf8_lossy(&buf[..n]).into_owned();
                }
            }
            Some(Self { _lib: lib, device, name, get_temp, get_clock, get_power, get_util, get_mem, shutdown })
        }
    }

    /// Temperatura do núcleo da GPU em °C.
    pub fn temperature(&self) -> Option<u32> {
        let mut t = 0u32;
        // sensor 0 = NVML_TEMPERATURE_GPU
        (unsafe { (self.get_temp)(self.device, 0, &mut t) } == 0).then_some(t)
    }

    fn clock(&self, kind: u32) -> Option<u32> {
        let f = self.get_clock?;
        let mut v = 0u32;
        (unsafe { f(self.device, kind, &mut v) } == 0).then_some(v)
    }

    pub fn stats(&self) -> GpuStats {
        let usage = self.get_util.and_then(|f| {
            let mut u = Utilization::default();
            (unsafe { f(self.device, &mut u) } == 0).then_some(u.gpu)
        });
        let power_w = self.get_power.and_then(|f| {
            let mut mw = 0u32;
            (unsafe { f(self.device, &mut mw) } == 0).then_some((mw + 500) / 1000)
        });
        let vram_used_mb = self.get_mem.and_then(|f| {
            let mut m = MemoryInfo::default();
            (unsafe { f(self.device, &mut m) } == 0).then_some((m.used / (1024 * 1024)) as u32)
        });
        GpuStats {
            name: self.name.clone(),
            temp: self.temperature(),
            usage,
            power_w,
            vram_used_mb,
            core_mhz: self.clock(0), // NVML_CLOCK_GRAPHICS
            mem_mhz: self.clock(2),  // NVML_CLOCK_MEM
        }
    }
}

impl Drop for NvmlGpu {
    fn drop(&mut self) {
        unsafe { (self.shutdown)() };
    }
}

// ------------------------------------------------------------------ Qualquer marca (WDDM / D3DKMT)
//
// O próprio Windows (Gerenciador de Tarefas) lê temperatura e clock de memória da placa pelo driver de vídeo,
// de qualquer fabricante (AMD, NVIDIA, Intel), sem biblioteca extra. É o plano B quando não há NVML.

#[repr(C)]
#[derive(Clone, Copy)]
struct KmtAdapterInfo {
    handle: u32,
    luid_low: u32,
    luid_high: i32,
    num_sources: u32,
    present_move_regions: i32,
}

#[repr(C)]
struct KmtEnumAdapters2 {
    num_adapters: u32,
    adapters: *mut KmtAdapterInfo,
}

#[repr(C)]
struct KmtQueryAdapterInfo {
    handle: u32,
    kind: u32,
    data: *mut c_void,
    size: u32,
}

#[repr(C)]
struct KmtCloseAdapter {
    handle: u32,
}

/// `D3DKMT_ADAPTER_PERFDATA`: temperatura em décimos de °C, clock da memória em Hz.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct KmtPerfData {
    physical_adapter_index: u32,
    memory_frequency: u64,
    max_memory_frequency: u64,
    max_memory_frequency_oc: u64,
    memory_bandwidth: u64,
    pcie_bandwidth: u64,
    fan_rpm: u32,
    power: u32,
    temperature: u32,
    power_state_override: u8,
}

#[repr(C)]
struct KmtRegistryInfo {
    adapter: [u16; 260],
    bios: [u16; 260],
    dac: [u16; 260],
    chip: [u16; 260],
}

/// `D3DKMT_SEGMENTSIZEINFO`: memória da placa, em bytes.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct KmtSegmentSize {
    dedicated_video: u64,
    dedicated_system: u64,
    shared_system: u64,
}

const KMT_TYPE_SEGMENTSIZE: u32 = 3;
const KMT_TYPE_ADAPTERTYPE: u32 = 15;
const KMT_TYPE_REGISTRYINFO: u32 = 8;
const KMT_TYPE_PERFDATA: u32 = 62;
const KMT_FLAG_RENDER: u32 = 1 << 0;
const KMT_FLAG_SOFTWARE: u32 = 1 << 2;
const KMT_FLAG_HYBRID_DISCRETE: u32 = 1 << 4;
const KMT_FLAG_HYBRID_INTEGRATED: u32 = 1 << 5;

type FnKmtEnum = unsafe extern "system" fn(*mut KmtEnumAdapters2) -> i32;
type FnKmtQuery = unsafe extern "system" fn(*mut KmtQueryAdapterInfo) -> i32;
type FnKmtClose = unsafe extern "system" fn(*mut KmtCloseAdapter) -> i32;

/// Adaptadores de vídeo do Windows abertos pelo gdi32 (fechados ao soltar).
struct Kmt {
    _lib: Library,
    query: FnKmtQuery,
    close: FnKmtClose,
    adapters: Vec<KmtAdapterInfo>,
}

impl Kmt {
    fn new() -> Option<Self> {
        unsafe {
            let lib = Library::new("gdi32.dll").ok()?;
            let enum_fn: FnKmtEnum = sym(&lib, b"D3DKMTEnumAdapters2\0")?;
            let query: FnKmtQuery = sym(&lib, b"D3DKMTQueryAdapterInfo\0")?;
            let close: FnKmtClose = sym(&lib, b"D3DKMTCloseAdapter\0")?;
            let mut e = KmtEnumAdapters2 { num_adapters: 0, adapters: std::ptr::null_mut() };
            if enum_fn(&mut e) != 0 || e.num_adapters == 0 {
                return None;
            }
            let mut list = vec![KmtAdapterInfo { handle: 0, luid_low: 0, luid_high: 0, num_sources: 0, present_move_regions: 0 }; e.num_adapters as usize];
            e.adapters = list.as_mut_ptr();
            if enum_fn(&mut e) != 0 {
                return None;
            }
            list.truncate(e.num_adapters as usize);
            Some(Self { _lib: lib, query, close, adapters: list })
        }
    }

    fn query_into<T>(&self, handle: u32, kind: u32, out: &mut T) -> bool {
        let mut q = KmtQueryAdapterInfo { handle, kind, data: out as *mut T as *mut c_void, size: std::mem::size_of::<T>() as u32 };
        unsafe { (self.query)(&mut q) == 0 }
    }

    fn flags(&self, handle: u32) -> u32 {
        let mut v = 0u32;
        if self.query_into(handle, KMT_TYPE_ADAPTERTYPE, &mut v) { v } else { 0 }
    }

    fn name(&self, handle: u32) -> String {
        let mut r: KmtRegistryInfo = unsafe { std::mem::zeroed() };
        if !self.query_into(handle, KMT_TYPE_REGISTRYINFO, &mut r) {
            return String::new();
        }
        let n = r.adapter.iter().position(|&c| c == 0).unwrap_or(r.adapter.len());
        String::from_utf16_lossy(&r.adapter[..n]).trim().to_string()
    }

    /// Memória dedicada em bytes (0 = não informada).
    fn dedicated_memory(&self, handle: u32) -> u64 {
        let mut s = KmtSegmentSize::default();
        if self.query_into(handle, KMT_TYPE_SEGMENTSIZE, &mut s) { s.dedicated_video } else { 0 }
    }

    fn perf(&self, handle: u32) -> Option<KmtPerfData> {
        let mut p = KmtPerfData::default();
        self.query_into(handle, KMT_TYPE_PERFDATA, &mut p).then_some(p)
    }
}

impl Drop for Kmt {
    fn drop(&mut self) {
        for a in &self.adapters {
            let mut c = KmtCloseAdapter { handle: a.handle };
            unsafe { (self.close)(&mut c) };
        }
    }
}

fn kmt_temp(p: &KmtPerfData) -> Option<u32> {
    let t = (p.temperature as f32 / 10.0).round() as u32;
    (1..150).contains(&t).then_some(t)
}

// ------------------------------------------------------------------ Uso e VRAM (contadores do Windows)

/// Uso e memória de vídeo pelos contadores de desempenho do Windows ("GPU Engine" e "GPU Adapter Memory"),
/// os mesmos do Gerenciador de Tarefas. Valem para qualquer marca de placa.
struct PdhGpu {
    query: PDH_HQUERY,
    engines: PDH_HCOUNTER,
    memory: PDH_HCOUNTER,
    /// Trecho do nome da instância que identifica a placa (`luid_0x........_0x........`), em minúsculas.
    luid: String,
}

/// Lê um contador de várias instâncias: `(nome da instância, valor)`.
unsafe fn pdh_array(counter: PDH_HCOUNTER) -> Vec<(String, f64)> {
    let (mut size, mut count) = (0u32, 0u32);
    let r = PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
    if r != 0x8000_07D2 || size == 0 {
        return Vec::new(); // PDH_MORE_DATA é o esperado nesta primeira chamada
    }
    // u64 para garantir o alinhamento que a estrutura (com `double`) exige.
    let mut buf = vec![0u64; (size as usize).div_ceil(8)];
    let p = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
    if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(p)) != 0 {
        return Vec::new();
    }
    (0..count as usize)
        .filter_map(|i| {
            let it = &*p.add(i);
            if it.FmtValue.CStatus > 1 {
                return None; // 0 = dado válido, 1 = dado novo
            }
            Some((it.szName.to_string().ok()?, it.FmtValue.Anonymous.doubleValue))
        })
        .collect()
}

impl PdhGpu {
    fn open(luid_high: i32, luid_low: u32) -> Option<Self> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let (mut engines, mut memory) = (PDH_HCOUNTER::default(), PDH_HCOUNTER::default());
            let e = PdhAddEnglishCounterW(query, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut engines);
            let m = PdhAddEnglishCounterW(query, w!("\\GPU Adapter Memory(*)\\Dedicated Usage"), 0, &mut memory);
            if e != 0 && m != 0 {
                PdhCloseQuery(query);
                return None;
            }
            let _ = PdhCollectQueryData(query); // primeira amostra: o uso precisa de duas para ser calculado
            Some(Self { query, engines: if e == 0 { engines } else { PDH_HCOUNTER::default() }, memory: if m == 0 { memory } else { PDH_HCOUNTER::default() }, luid: format!("luid_0x{:08x}_0x{:08x}", luid_high as u32, luid_low) })
        }
    }

    /// `(uso em %, VRAM usada em MB)`.
    fn read(&self) -> (Option<u32>, Option<u32>) {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return (None, None);
            }
            // Uso: soma por motor entre os programas e fica com o motor mais ocupado (como o Gerenciador de Tarefas).
            let usage = (!self.engines.0.is_null()).then(|| {
                let mut per_engine: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
                for (name, v) in pdh_array(self.engines) {
                    let name = name.to_lowercase();
                    if !name.contains(&self.luid) {
                        continue;
                    }
                    let engine = name.split("_phys_").nth(1).unwrap_or("").to_string();
                    *per_engine.entry(engine).or_default() += v;
                }
                per_engine.values().copied().fold(0.0, f64::max).min(100.0).round() as u32
            });
            let vram = (!self.memory.0.is_null()).then(|| {
                let bytes: f64 = pdh_array(self.memory).into_iter().filter(|(n, _)| n.to_lowercase().contains(&self.luid)).map(|(_, v)| v).sum();
                (bytes / (1024.0 * 1024.0)).round() as u32
            });
            (usage, vram)
        }
    }
}

impl Drop for PdhGpu {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// GPU de qualquer fabricante, lida pelo driver de vídeo do Windows.
pub struct KmtGpu {
    kmt: Kmt,
    handle: u32,
    name: String,
    pdh: Option<PdhGpu>,
}

/// Ordem de preferência entre as placas do PC (a maior vence): a dedicada antes da integrada e, num desktop com as
/// duas (o Windows não marca qual é qual), a de mais memória própria. Informar a temperatura só desempata.
fn adapter_rank(flags: u32, dedicated_memory: u64, has_temp: bool) -> (bool, bool, u64, bool) {
    (flags & KMT_FLAG_HYBRID_DISCRETE != 0, flags & KMT_FLAG_HYBRID_INTEGRATED == 0, dedicated_memory, has_temp)
}

impl KmtGpu {
    pub fn open() -> Option<Self> {
        let kmt = Kmt::new()?;
        let best = kmt
            .adapters
            .iter()
            .filter(|a| {
                let f = kmt.flags(a.handle);
                f & KMT_FLAG_RENDER != 0 && f & KMT_FLAG_SOFTWARE == 0
            })
            .max_by_key(|a| {
                let has_temp = kmt.perf(a.handle).and_then(|p| kmt_temp(&p)).is_some();
                adapter_rank(kmt.flags(a.handle), kmt.dedicated_memory(a.handle), has_temp)
            })
            .copied()?;
        let name = kmt.name(best.handle);
        let pdh = PdhGpu::open(best.luid_high, best.luid_low);
        Some(Self { kmt, handle: best.handle, name, pdh })
    }

    pub fn stats(&self) -> GpuStats {
        let p = self.kmt.perf(self.handle);
        let (usage, vram_used_mb) = self.pdh.as_ref().map_or((None, None), |d| d.read());
        GpuStats {
            name: self.name.clone(),
            temp: p.as_ref().and_then(kmt_temp),
            usage,
            vram_used_mb,
            mem_mhz: p.as_ref().map(|p| (p.memory_frequency / 1_000_000) as u32).filter(|&m| m > 0),
            ..Default::default()
        }
    }
}

/// Texto de diagnóstico: cada adaptador de vídeo do Windows e o que o driver informa.
pub fn kmt_diagnose_text() -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    let Some(kmt) = Kmt::new() else {
        return "interface de vídeo do Windows (D3DKMT) indisponível\n".into();
    };
    for (i, a) in kmt.adapters.iter().enumerate() {
        let f = kmt.flags(a.handle);
        let kind = [
            (KMT_FLAG_RENDER, "render"),
            (KMT_FLAG_SOFTWARE, "software"),
            (KMT_FLAG_HYBRID_DISCRETE, "híbrida-dedicada"),
            (KMT_FLAG_HYBRID_INTEGRATED, "híbrida-integrada"),
        ]
        .iter()
        .filter(|(bit, _)| f & bit != 0)
        .map(|(_, n)| *n)
        .collect::<Vec<_>>()
        .join(",");
        let _ = writeln!(s, "adaptador {i}: {:?}  tipo={f:#x} [{kind}]  memória dedicada={} MB", kmt.name(a.handle), kmt.dedicated_memory(a.handle) >> 20);
        match kmt.perf(a.handle) {
            Some(p) => {
                let _ = writeln!(
                    s,
                    "  desempenho: temperatura={} (bruto {} décimos de °C)  ventoinha={} rpm  potência={}  clock da memória={} MHz",
                    kmt_temp(&p).map_or("indisponível".into(), |t| format!("{t} °C")),
                    p.temperature,
                    p.fan_rpm,
                    p.power,
                    p.memory_frequency / 1_000_000
                );
            }
            None => {
                let _ = writeln!(s, "  desempenho: o driver não informa (temperatura indisponível por esta via)");
            }
        }
    }
    s
}

/// Placa de vídeo em uso: NVIDIA pelo NVML (mais completo); qualquer outra, pelo driver do Windows.
pub enum Gpu {
    Nvml(NvmlGpu),
    Kmt(KmtGpu),
}

impl Gpu {
    pub fn open() -> Option<Self> {
        NvmlGpu::open().map(Gpu::Nvml).or_else(|| KmtGpu::open().map(Gpu::Kmt))
    }

    pub fn stats(&self) -> GpuStats {
        match self {
            Gpu::Nvml(g) => g.stats(),
            Gpu::Kmt(g) => g.stats(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    #[test]
    fn dedicated_card_wins_over_the_integrated_one() {
        // Desktop com Ryzen que tem vídeo integrado: o Windows marca as duas só como "render".
        let igpu = adapter_rank(KMT_FLAG_RENDER, GB / 2, true);
        let card = adapter_rank(KMT_FLAG_RENDER, 16 * GB, true);
        let sleeping_card = adapter_rank(KMT_FLAG_RENDER, 16 * GB, false);
        assert!(card > igpu && sleeping_card > igpu);
        // Notebook híbrido: vale a marca do Windows, mesmo que a integrada reserve mais memória.
        let igpu = adapter_rank(KMT_FLAG_RENDER | KMT_FLAG_HYBRID_INTEGRATED, 8 * GB, true);
        let card = adapter_rank(KMT_FLAG_RENDER | KMT_FLAG_HYBRID_DISCRETE, 4 * GB, false);
        assert!(card > igpu);
    }
}
