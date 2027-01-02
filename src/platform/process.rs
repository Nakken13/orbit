//! Job objects and process measurements.

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::time::Duration;

use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::Foundation::STILL_ACTIVE;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

use super::Handle;

/// Groups a terminal's process tree.
///
/// Deliberately *not* kill-on-close: users launch editors and servers from terminals, and closing
/// the terminal must not take those down. The job exists to identify, measure and, only after an
/// explicit confirmation, terminate the tree.
pub struct Job(Handle);

impl Job {
    pub fn new() -> std::io::Result<Self> {
        // SAFETY: documented calls with valid pointers and sizes.
        unsafe {
            let job =
                Handle::new(CreateJobObjectW(null(), null())).ok_or_else(std::io::Error::last_os_error)?;
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_BREAKAWAY_OK;
            SetInformationJobObject(
                job.raw(),
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            Ok(Self(job))
        }
    }

    pub fn raw(&self) -> windows_sys::Win32::Foundation::HANDLE {
        self.0.raw()
    }

    /// Process ids currently in the job (capped at 512).
    pub fn pids(&self) -> Vec<u32> {
        const CAP: usize = 512;
        #[repr(C)]
        struct List {
            assigned: u32,
            listed: u32,
            ids: [usize; CAP],
        }
        // SAFETY: `List` matches JOBOBJECT_BASIC_PROCESS_ID_LIST with a longer trailing array.
        unsafe {
            let mut list: Box<List> = Box::new(zeroed());
            QueryInformationJobObject(
                self.raw(),
                JobObjectBasicProcessIdList,
                (&raw mut *list).cast(),
                size_of::<List>() as u32,
                null_mut(),
            );
            let n = (list.listed as usize).min(CAP);
            list.ids[..n].iter().map(|&id| id as u32).collect()
        }
    }

    pub fn contains(&self, pid: u32) -> bool {
        // SAFETY: the process handle is owned and valid for the query.
        unsafe {
            let Some(p) = Handle::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)) else {
                return false;
            };
            let mut result = 0;
            IsProcessInJob(p.raw(), self.raw(), &mut result) != 0 && result != 0
        }
    }

    /// Terminates every process in the job. Only call after explicit user confirmation.
    pub fn terminate(&self) {
        // SAFETY: valid job handle.
        unsafe { TerminateJobObject(self.raw(), 1) };
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Usage {
    pub private_bytes: u64,
    pub working_set: u64,
    /// Accumulated kernel + user time in 100 ns units.
    pub cpu_time: u64,
}

impl std::ops::AddAssign for Usage {
    fn add_assign(&mut self, o: Self) {
        self.private_bytes += o.private_bytes;
        self.working_set += o.working_set;
        self.cpu_time += o.cpu_time;
    }
}

fn usage_of(h: windows_sys::Win32::Foundation::HANDLE) -> Usage {
    let ticks = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    // SAFETY: out-parameters are valid and sized.
    unsafe {
        let mut m: PROCESS_MEMORY_COUNTERS_EX = zeroed();
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        GetProcessMemoryInfo(h, (&raw mut m).cast(), size);
        let (mut c, mut e, mut k, mut u) = (zeroed(), zeroed(), zeroed(), zeroed());
        GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u);
        Usage {
            private_bytes: m.PrivateUsage as u64,
            working_set: m.WorkingSetSize as u64,
            cpu_time: ticks(k) + ticks(u),
        }
    }
}

pub fn own_usage() -> Usage {
    // SAFETY: pseudo handle, never closed.
    usage_of(unsafe { GetCurrentProcess() })
}

/// Percentage of the whole computer that this processor time is, over a span of real time.
pub fn load_percent(cpu_time: u64, span: Duration) -> f32 {
    let cores = std::thread::available_parallelism().map_or(1, usize::from) as f32;
    cpu_time as f32 / 1e7 / span.as_secs_f32().max(0.1) / cores * 100.0
}

/// When the process that has this number was started, if it still runs. The two together name one process:
/// Windows gives the number of an ended one to another.
pub fn started(pid: u32) -> Option<u64> {
    // SAFETY: OpenProcess result is owned by Handle.
    let h = Handle::new(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) })?;
    let (mut code, mut created) = (0, FILETIME::default());
    let (mut exited, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: a valid handle and live out-parameters.
    let known = unsafe {
        GetExitCodeProcess(h.raw(), &mut code) != 0
            && GetProcessTimes(h.raw(), &mut created, &mut exited, &mut kernel, &mut user) != 0
    };
    let ticks = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
    (known && code == STILL_ACTIVE as u32).then_some(ticks)
}

pub fn pid_usage(pid: u32) -> Option<Usage> {
    // SAFETY: OpenProcess result is owned by Handle.
    let h = Handle::new(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) })?;
    Some(usage_of(h.raw()))
}

/// Bytes in MB, or in GB from one of them on.
pub fn amount(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb < 1024.0 { format!("{mb:.0} MB") } else { format!("{:.1} GB", mb / 1024.0) }
}

/// Processes read together: a session with its children, or Orbit itself.
#[derive(Clone, Debug, Default)]
pub struct Measure {
    /// How many there are, whether or not Windows let them be read.
    pub processes: usize,
    /// Processor time of each process that could be read.
    times: Vec<(u32, u64)>,
    pub private_bytes: u64,
    pub working_set: u64,
    /// Percentage of the whole computer since the measure before, if there was one.
    pub cpu: Option<f32>,
}

impl Measure {
    pub fn take(pids: &[u32]) -> Self {
        let mut all = Self { processes: pids.len(), ..Self::default() };
        for &pid in pids {
            let Some(u) = pid_usage(pid).filter(|u| u.private_bytes > 0) else { continue };
            all.times.push((pid, u.cpu_time));
            all.private_bytes += u.private_bytes;
            all.working_set += u.working_set;
        }
        all
    }

    /// How many processes could be read.
    pub fn read(&self) -> usize {
        self.times.len()
    }

    pub fn since(mut self, before: Option<&Self>, span: Duration) -> Self {
        self.cpu = before
            .filter(|_| !self.times.is_empty())
            .map(|b| load_percent(busy(&b.times, &self.times), span));
        self
    }

    /// Says so when some processes could not be read: a sum with holes is not a total.
    pub fn memory(&self) -> Option<String> {
        let mb = self.private_bytes as f64 / 1_048_576.0;
        let words = if mb < 1.0 { "Under 1 MB".to_owned() } else { amount(self.private_bytes) };
        match self.read() {
            0 => None,
            read if read < self.processes => (mb >= 1.0).then(|| format!("At least {:.0} MB", mb.floor())),
            _ => Some(words),
        }
    }
}

/// Processor time used between two readings. All the time of a new process is new.
fn busy(before: &[(u32, u64)], now: &[(u32, u64)]) -> u64 {
    let old = |pid| before.iter().find(|(p, _)| *p == pid).map_or(0, |(_, time)| *time);
    now.iter().map(|(pid, time)| time.saturating_sub(old(*pid))).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure(processes: usize, times: &[(u32, u64)], private_bytes: u64) -> Measure {
        Measure { processes, times: times.to_vec(), private_bytes, ..Measure::default() }
    }

    #[test]
    fn processor_time_counts_new_processes_and_never_goes_back() {
        let before = [(1, 100), (2, 900)];
        assert_eq!(busy(&before, &[(1, 130), (2, 900)]), 30);
        assert_eq!(busy(&before, &[(1, 130)]), 30, "a process that ended does not hide the others");
        assert_eq!(busy(&before, &[(1, 100), (3, 40)]), 40, "a process that started since");
        assert_eq!(busy(&before, &[(1, 20)]), 0, "a number that Windows gave to another process");
    }

    #[test]
    fn memory_is_a_total_only_when_every_process_was_read() {
        let mb = 1 << 20;
        assert_eq!(measure(1, &[(1, 0)], 84 * mb).memory().as_deref(), Some("84 MB"));
        assert_eq!(measure(2, &[(1, 0)], 84 * mb).memory().as_deref(), Some("At least 84 MB"));
        assert_eq!(measure(1, &[(1, 0)], 1000).memory().as_deref(), Some("Under 1 MB"));
        assert_eq!(measure(2, &[], 0).memory(), None);
        assert_eq!(measure(2, &[(1, 0)], 1000).memory(), None, "at least nothing is no figure");
    }

    #[test]
    fn amounts_change_unit_at_a_gigabyte() {
        assert_eq!(amount(84 << 20), "84 MB");
        assert_eq!(amount(3 << 29), "1.5 GB");
    }

    #[test]
    fn a_load_needs_a_measure_before() {
        let span = Duration::from_secs(2);
        let first = measure(1, &[(1, 0)], 1);
        assert_eq!(first.clone().since(None, span).cpu, None);
        let cores = std::thread::available_parallelism().map_or(1, usize::from) as f32;
        let load = measure(1, &[(1, 20_000_000)], 1).since(Some(&first), span).cpu.unwrap();
        assert!((load - 100.0 / cores).abs() < 0.1, "one core for two seconds: {load}");
        assert_eq!(measure(1, &[], 0).since(Some(&first), span).cpu, None, "nothing was read");
    }

    /// Run with `--release --ignored --nocapture`.
    #[test]
    #[ignore = "a timing, not a check"]
    fn fifteen_sessions_of_ten_processes() {
        let sessions = vec![vec![std::process::id(); 10]; 15];
        let start = std::time::Instant::now();
        for pids in &sessions {
            assert_eq!(Measure::take(pids).read(), 10);
        }
        println!("150 processes in {:?}", start.elapsed());
    }
}
