//! Figures read from Windows: this process, the programs it started and the whole computer.

use std::collections::HashMap;
use std::mem::{size_of, size_of_val, zeroed};
use std::ptr::{null, null_mut};

use orbit::platform::process::{Usage, own_usage, pid_usage};
use orbit::platform::{Handle, wide};
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Performance::*;
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::System::SystemInformation::{GetSystemTime, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::*;

use crate::results::{Machine, round};

/// Processor time used so far, in 100 ns units over all cores.
#[derive(Clone, Debug, Default)]
pub struct Sample {
    pub busy: u64,
    pub total: u64,
    pub own: u64,
    /// Every program below this one, console hosts included. One that ends between two samples counts as
    /// background, which matters only for `churn`.
    pub children: HashMap<u32, Usage>,
    /// Threads of this process.
    pub threads: Option<u32>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Shares {
    pub own: f64,
    pub children: f64,
    /// Everything else that ran on the computer.
    pub background: f64,
}

/// Percentages of the whole processor between two samples. `None` when no time passed.
pub fn shares(before: &Sample, after: &Sample) -> Option<Shares> {
    let total = after.total.saturating_sub(before.total);
    if total == 0 {
        return None;
    }
    let own = after.own.saturating_sub(before.own);
    let earlier = |pid: &u32| before.children.get(pid).map_or(0, |u| u.cpu_time);
    let used = |(pid, now): (&u32, &Usage)| now.cpu_time.saturating_sub(earlier(pid));
    let children: u64 = after.children.iter().map(used).sum();
    let background = after.busy.saturating_sub(before.busy).saturating_sub(own + children);
    let percent = |v: u64| v as f64 / total as f64 * 100.0;
    Some(Shares { own: percent(own), children: percent(children), background: percent(background) })
}

/// Processes started by `root`, directly or not. `entries` holds each process and its parent.
/// Windows reuses numbers, so `younger(child, parent)` must confirm the link.
fn descendants(entries: &[(u32, u32)], root: u32, younger: impl Fn(u32, u32) -> bool) -> Vec<u32> {
    let mut found = vec![root];
    let mut next = 0;
    while let Some(&parent) = found.get(next) {
        next += 1;
        for &(pid, p) in entries {
            if p == parent && !found.contains(&pid) && younger(pid, parent) {
                found.push(pid);
            }
        }
    }
    found.split_off(1)
}

pub fn sample() -> Sample {
    let own = std::process::id();
    let processes = processes();
    let entries: Vec<(u32, u32)> = processes.iter().map(|p| (p.0, p.1)).collect();
    let children = descendants(&entries, own, |child, parent| {
        created(child).zip(created(parent)).is_some_and(|(c, p)| c >= p)
    });
    let children = children.into_iter().filter_map(|pid| Some((pid, pid_usage(pid)?))).collect();
    let (busy, total) = system_times();
    let threads = processes.iter().find(|p| p.0 == own).map(|p| p.2);
    Sample { busy, total, own: own_usage().cpu_time, children, threads }
}

/// Number, parent and thread count of every process.
fn processes() -> Vec<(u32, u32, u32)> {
    let mut all = Vec::new();
    // SAFETY: the entry carries its size and the snapshot handle is owned.
    unsafe {
        let Some(snapshot) = Handle::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)) else { return all };
        let mut e: PROCESSENTRY32W = zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot.raw(), &mut e) != 0;
        while more {
            all.push((e.th32ProcessID, e.th32ParentProcessID, e.cntThreads));
            more = Process32NextW(snapshot.raw(), &mut e) != 0;
        }
    }
    all
}

fn ticks(f: FILETIME) -> u64 {
    (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)
}

fn created(pid: u32) -> Option<u64> {
    // SAFETY: the handle is owned and the out-parameters are valid.
    unsafe {
        let h = Handle::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid))?;
        let (mut c, mut e, mut k, mut u) = (zeroed(), zeroed(), zeroed(), zeroed());
        (GetProcessTimes(h.raw(), &mut c, &mut e, &mut k, &mut u) != 0).then(|| ticks(c))
    }
}

/// Busy and total time of all cores. Both stay 0 when Windows does not answer.
fn system_times() -> (u64, u64) {
    // SAFETY: plain out-parameter call.
    unsafe {
        let (mut idle, mut kernel, mut user) = (zeroed(), zeroed(), zeroed());
        if GetSystemTimes(&mut idle, &mut kernel, &mut user) == 0 {
            return (0, 0);
        }
        // Kernel time includes idle time.
        let total = ticks(kernel) + ticks(user);
        (total.saturating_sub(ticks(idle)), total)
    }
}

pub fn handles() -> Option<u32> {
    let mut n = 0;
    // SAFETY: pseudo handle and valid out-parameter.
    let ok = unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut n) };
    (ok != 0).then_some(n)
}

/// Adds up the instances of one process, one per graphics card. They are named like
/// `pid_42_luid_0x0_0x1_phys_0`. `None` when there is none.
fn sum_of(pid: u32, instances: impl Iterator<Item = (String, u64)>) -> Option<u64> {
    let own = format!("pid_{pid}_");
    instances.filter(|(name, _)| name.starts_with(&own)).map(|(_, bytes)| bytes).reduce(|a, b| a + b)
}

/// Dedicated and shared graphics memory of this process in bytes.
pub fn gpu_memory() -> Option<(u64, u64)> {
    let mut query = null_mut();
    // SAFETY: the query is closed once, after its last use.
    unsafe {
        if PdhOpenQueryW(null(), 0, &mut query) != 0 {
            return None;
        }
        let read = || {
            let dedicated = add_counter(query, r"\GPU Process Memory(*)\Dedicated Usage")?;
            let shared = add_counter(query, r"\GPU Process Memory(*)\Shared Usage")?;
            if PdhCollectQueryData(query) != 0 {
                return None;
            }
            Some((own_sum(dedicated)?, own_sum(shared)?))
        };
        let result = read();
        PdhCloseQuery(query);
        result
    }
}

/// # Safety
/// `query` must be open.
unsafe fn add_counter(query: PDH_HQUERY, path: &str) -> Option<PDH_HCOUNTER> {
    let mut counter = null_mut();
    // SAFETY: the path is a valid wide string and the caller keeps the query open.
    let status = unsafe { PdhAddEnglishCounterW(query, wide(path).as_ptr(), 0, &mut counter) };
    (status == 0).then_some(counter)
}

/// # Safety
/// `counter` must belong to an open query that has collected data.
unsafe fn own_sum(counter: PDH_HCOUNTER) -> Option<u64> {
    // SAFETY: the buffer has the size Windows asked for and the alignment of the items at its start.
    // Names point into the same buffer, which outlives them.
    unsafe {
        let (mut size, mut count) = (0, 0);
        let status = PdhGetFormattedCounterArrayW(counter, PDH_FMT_LARGE, &mut size, &mut count, null_mut());
        if status != PDH_MORE_DATA {
            return None;
        }
        let mut buffer = vec![0u64; (size as usize).div_ceil(size_of::<u64>())];
        let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_LARGE, &mut size, &mut count, items) != 0 {
            return None;
        }
        let items = std::slice::from_raw_parts(items, count as usize);
        let valid = |i: &&PDH_FMT_COUNTERVALUE_ITEM_W| {
            matches!(i.FmtValue.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA)
        };
        let named = items.iter().filter(valid).map(|i| {
            let len = (0..).take_while(|&n| *i.szName.add(n) != 0).count();
            let name = String::from_utf16_lossy(std::slice::from_raw_parts(i.szName, len));
            (name, i.FmtValue.Anonymous.largeValue.max(0) as u64)
        });
        sum_of(std::process::id(), named)
    }
}

/// Share of physical memory in use, and its size in bytes.
pub fn memory() -> (f64, u64) {
    // SAFETY: the structure is valid and carries its size.
    unsafe {
        let mut m: MEMORYSTATUSEX = zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        GlobalMemoryStatusEx(&mut m);
        let used = m.ullTotalPhys.saturating_sub(m.ullAvailPhys);
        (used as f64 / m.ullTotalPhys.max(1) as f64 * 100.0, m.ullTotalPhys)
    }
}

/// `gpu` is the renderer that OpenGL reports.
pub fn describe(gpu: String) -> Machine {
    Machine {
        cpu: registry(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString"),
        threads: std::thread::available_parallelism().map_or(0, usize::from),
        memory_gb: round(memory().1 as f64 / (1u64 << 30) as f64),
        windows: registry(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber"),
        gpu,
    }
}

/// A text value of the computer's registry, empty when absent.
fn registry(key: &str, value: &str) -> String {
    let mut buffer = [0u16; 256];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: the buffer and its size in bytes match; the result is checked before use.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(key).as_ptr(),
            wide(value).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != 0 {
        return String::new();
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..len]).trim().to_owned()
}

/// Date and time in UTC.
pub fn now() -> String {
    // SAFETY: plain out-parameter call.
    let t = unsafe {
        let mut t = zeroed();
        GetSystemTime(&mut t);
        t
    };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_of(busy: u64, total: u64, own: u64, children: &[(u32, u64)]) -> Sample {
        Sample {
            busy,
            total,
            own,
            children: children
                .iter()
                .map(|&(pid, cpu_time)| (pid, Usage { cpu_time, ..Default::default() }))
                .collect(),
            threads: None,
        }
    }

    #[test]
    fn background_is_what_neither_orbit_nor_its_children_used() {
        let before = sample_of(1000, 10_000, 50, &[(1, 100), (2, 500)]);
        // Process 2 ended, process 3 is new.
        let after = sample_of(1600, 11_000, 100, &[(1, 200), (3, 150)]);
        let s = shares(&before, &after).unwrap();
        assert_eq!(s, Shares { own: 5.0, children: 25.0, background: 30.0 });
        assert_eq!(shares(&before, &before), None);
    }

    #[test]
    fn background_is_never_negative() {
        let after = sample_of(10, 100, 12, &[]);
        assert_eq!(shares(&Sample::default(), &after).unwrap().background, 0.0);
    }

    #[test]
    fn descendants_include_grandchildren_and_skip_reused_numbers() {
        // 9 names 1 as its parent but is older: its real parent had the same number.
        let entries = [(1, 0), (2, 1), (3, 2), (4, 0), (5, 4), (9, 1), (10, 9)];
        let mut found = descendants(&entries, 1, |child, _| child != 9);
        found.sort_unstable();
        assert_eq!(found, [2, 3]);
        // Process 0 is its own parent.
        assert_eq!(descendants(&[(0, 0), (4, 0)], 0, |_, _| true), [4]);
    }

    #[test]
    fn a_started_program_is_found_until_it_ends() {
        let mut child = std::process::Command::new("cmd")
            .args(["/d", "/c", "pause"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let during = sample();
        drop(child.stdin.take());
        child.wait().unwrap();
        assert!(during.children.contains_key(&child.id()), "{:?}", during.children);
        assert!(!sample().children.contains_key(&child.id()));
        assert!(during.threads.is_some_and(|n| n >= 1));
    }

    #[test]
    fn graphics_memory_of_this_process_is_unknown_when_windows_lists_none() {
        let listed =
            [("pid_7_luid_0x0_0x1_phys_0", 100), ("pid_7_luid_0x0_0x2_phys_0", 20), ("pid_77_luid", 5)];
        let sum = |pid| sum_of(pid, listed.into_iter().map(|(n, v)| (n.to_owned(), v)));
        assert_eq!(sum(7), Some(120));
        assert_eq!(sum(8), None);
    }

    #[test]
    fn windows_answers_every_question() {
        assert!(handles().is_some_and(|n| n > 0));
        let (load, size) = memory();
        assert!((1.0..=100.0).contains(&load) && size > 1 << 30, "{load} {size}");
        let m = describe("x".into());
        assert!(!m.cpu.is_empty() && m.threads > 0 && m.memory_gb > 1.0 && !m.windows.is_empty(), "{m:?}");
        let now = now();
        assert!(now.len() == 20 && now.starts_with("20") && now.ends_with('Z'), "{now}");
    }
}
