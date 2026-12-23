//! Load of the whole computer: processor, memory and graphics.

use std::collections::HashMap;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Performance::*;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::GetSystemTimes;

use super::wide;

const INTERVAL: Duration = Duration::from_secs(2);

/// Percentages from 0 to 100. `None` when Windows gives no value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Load {
    pub cpu: Option<u8>,
    pub gpu: Option<u8>,
    pub memory: Option<u8>,
    pub memory_used: u64,
    pub memory_total: u64,
}

/// Measures on its own thread, and only when asked, so a hidden bar costs nothing.
pub struct Monitor {
    ask: Sender<()>,
    latest: Arc<Mutex<Load>>,
    asked: Option<Instant>,
}

impl Monitor {
    /// `changed` runs on the measuring thread whenever there is something new to show.
    pub fn start(changed: impl Fn() + Send + 'static) -> Self {
        let (ask, asks) = channel();
        let latest = Arc::new(Mutex::new(Load::default()));
        let shared = latest.clone();
        std::thread::spawn(move || {
            // Processor and graphics loads are differences between two readings.
            let mut times = cpu_times();
            let mut gpu = Gpu::open();
            std::thread::sleep(Duration::from_millis(500));
            // Ends when the monitor is dropped.
            while asks.recv().is_ok() {
                let now = cpu_times();
                let (used, total) = memory();
                let load = Load {
                    cpu: times.zip(now).and_then(|(a, b)| busy(a, b)),
                    gpu: gpu.as_mut().and_then(Gpu::read),
                    memory: (total > 0).then(|| percent(used as f64 / total as f64 * 100.0)),
                    memory_used: used,
                    memory_total: total,
                };
                times = now;
                if std::mem::replace(&mut *shared.lock(), load) != load {
                    changed();
                }
            }
        });
        Self { ask, latest, asked: None }
    }

    /// Latest load and the time until it should be read again.
    pub fn read(&mut self) -> (Load, Duration) {
        let age = self.asked.map_or(INTERVAL, |t| t.elapsed());
        let next = if age >= INTERVAL {
            self.asked = Some(Instant::now());
            let _ = self.ask.send(());
            INTERVAL
        } else {
            INTERVAL - age
        };
        (*self.latest.lock(), next)
    }
}

fn percent(v: f64) -> u8 {
    v.round().clamp(0.0, 100.0) as u8
}

/// Idle and total processor time over all cores since Windows started.
fn cpu_times() -> Option<(u64, u64)> {
    let ticks = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    // SAFETY: plain out-parameter call.
    unsafe {
        let (mut idle, mut kernel, mut user) = (zeroed(), zeroed(), zeroed());
        // Kernel time includes idle time.
        (GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0)
            .then(|| (ticks(idle), ticks(kernel) + ticks(user)))
    }
}

fn busy(before: (u64, u64), now: (u64, u64)) -> Option<u8> {
    let (idle, total) = (now.0.saturating_sub(before.0), now.1.saturating_sub(before.1));
    (total > 0).then(|| percent((1.0 - idle as f64 / total as f64) * 100.0))
}

/// Used and total physical memory in bytes, zero when unknown.
fn memory() -> (u64, u64) {
    // SAFETY: the structure is valid and carries its size.
    unsafe {
        let mut m: MEMORYSTATUSEX = zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) == 0 {
            return (0, 0);
        }
        (m.ullTotalPhys.saturating_sub(m.ullAvailPhys), m.ullTotalPhys)
    }
}

/// Windows publishes graphics load per process and engine through performance counters.
struct Gpu {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl Gpu {
    fn open() -> Option<Self> {
        // SAFETY: documented calls with valid pointers. Dropping `gpu` closes the query.
        unsafe {
            let mut gpu = Self { query: zeroed(), counter: zeroed() };
            if PdhOpenQueryW(null(), 0, &mut gpu.query) != 0 {
                gpu.query = zeroed();
                return None;
            }
            let path = wide(r"\GPU Engine(*)\Utilization Percentage");
            if PdhAddEnglishCounterW(gpu.query, path.as_ptr(), 0, &mut gpu.counter) != 0 {
                return None;
            }
            PdhCollectQueryData(gpu.query);
            Some(gpu)
        }
    }

    fn read(&mut self) -> Option<u8> {
        // SAFETY: the buffer has the size Windows asked for and the alignment of the items at its
        // start. Names point into the same buffer, which outlives them.
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let (mut size, mut count) = (0, 0);
            let format = PDH_FMT_DOUBLE;
            let status =
                PdhGetFormattedCounterArrayW(self.counter, format, &mut size, &mut count, null_mut());
            if status != PDH_MORE_DATA {
                return None;
            }
            let mut buffer = vec![0u64; (size as usize).div_ceil(size_of::<u64>())];
            let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(self.counter, format, &mut size, &mut count, items) != 0 {
                return None;
            }
            let engines = std::slice::from_raw_parts(items, count as usize)
                .iter()
                .filter(|i| matches!(i.FmtValue.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA))
                .map(|i| {
                    let len = (0..).take_while(|&n| *i.szName.add(n) != 0).count();
                    let name = String::from_utf16_lossy(std::slice::from_raw_parts(i.szName, len));
                    (name, i.FmtValue.Anonymous.doubleValue)
                });
            busiest_engine(engines)
        }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        if self.query != unsafe { zeroed() } {
            // SAFETY: we own the query and drop runs once.
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}

/// Adds up the processes on each engine and keeps the busiest engine, like Task Manager.
/// Names look like `pid_42_luid_0x0_0x1_phys_0_eng_3_engtype_3D`.
fn busiest_engine(values: impl Iterator<Item = (String, f64)>) -> Option<u8> {
    let mut engines: HashMap<String, f64> = HashMap::new();
    for (name, v) in values {
        let engine = name.find("luid_").map_or(name.as_str(), |i| &name[i..]);
        *engines.entry(engine.to_owned()).or_default() += v;
    }
    engines.into_values().reduce(f64::max).map(percent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processor_load_is_the_share_of_time_not_idle() {
        assert_eq!(busy((100, 200), (175, 300)), Some(25));
        assert_eq!(busy((100, 200), (100, 300)), Some(100));
        assert_eq!(busy((100, 200), (100, 200)), None);
    }

    #[test]
    fn graphics_load_sums_processes_and_keeps_the_busiest_engine() {
        let v = [
            ("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 20.0),
            ("pid_2_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 15.0),
            ("pid_1_luid_0x0_0x1_phys_0_eng_1_engtype_Copy", 30.0),
        ];
        assert_eq!(busiest_engine(v.into_iter().map(|(n, v)| (n.to_owned(), v))), Some(35));
        assert_eq!(busiest_engine(std::iter::empty()), None);
    }

    #[test]
    fn monitor_reports_this_computer() {
        let (tx, rx) = channel();
        let mut m = Monitor::start(move || {
            let _ = tx.send(());
        });
        assert_eq!(m.read().0, Load::default());
        rx.recv_timeout(Duration::from_secs(20)).unwrap();
        let load = m.read().0;
        assert!(load.cpu.is_some() && load.memory.is_some_and(|p| p > 0), "{load:?}");
        assert!(load.memory_used < load.memory_total);
    }
}
