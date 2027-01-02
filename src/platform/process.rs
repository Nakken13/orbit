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
