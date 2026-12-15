//! Diagnóstico real: memória privada e CPU do JARVIS e de todos os processos filhos (WebView2).

use serde::Serialize;
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcInfo {
    pub pid: u32,
    pub name: String,
    pub private_mb: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostics {
    pub processes: Vec<ProcInfo>,
    pub total_private_mb: f64,
    pub cpu_percent: f64,
    pub capsule_alive: bool,
    pub mic: String,
    pub hotkey: String,
}

/// Processo raiz e todos os descendentes, sem travar em ciclos de PIDs reaproveitados.
pub fn descendant_pids(root: u32, table: &[(u32, u32)]) -> Vec<u32> {
    let mut seen = HashSet::from([root]);
    let mut out = vec![root];
    let mut i = 0;
    while i < out.len() {
        let parent = out[i];
        for &(pid, ppid) in table {
            if ppid == parent && seen.insert(pid) {
                out.push(pid);
            }
        }
        i += 1;
    }
    out
}

#[cfg(windows)]
pub(crate) mod win {
    use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
    use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    /// (pid, pid do pai, nome do executável) de todos os processos.
    pub fn process_table() -> Vec<(u32, u32, String)> {
        let mut out = Vec::new();
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            if Process32FirstW(snap, &mut e).is_ok() {
                loop {
                    let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                    out.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..len])));
                    if Process32NextW(snap, &mut e).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
        out
    }

    fn open(pid: u32) -> Option<HANDLE> {
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok() }
    }

    /// Memória privada (commit) em bytes.
    pub fn private_bytes(pid: u32) -> Option<u64> {
        let h = open(pid)?;
        let mut c = PROCESS_MEMORY_COUNTERS_EX { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
        let ok = unsafe {
            GetProcessMemoryInfo(h, &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS, c.cb).is_ok()
        };
        unsafe { let _ = CloseHandle(h); }
        ok.then_some(c.PrivateUsage as u64)
    }

    /// Tempo de CPU (kernel + usuário) em unidades de 100 ns.
    pub fn cpu_time(pid: u32) -> Option<u64> {
        let h = open(pid)?;
        let (mut a, mut b, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        let ok = unsafe { GetProcessTimes(h, &mut a, &mut b, &mut k, &mut u).is_ok() };
        unsafe { let _ = CloseHandle(h); }
        let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        ok.then(|| ft(k) + ft(u))
    }
}

/// Mede todos os processos do JARVIS; bloqueia por `sample` para calcular a CPU média.
#[cfg(windows)]
pub fn measure(sample: std::time::Duration) -> (Vec<ProcInfo>, f64, f64) {
    let table = win::process_table();
    let pairs: Vec<(u32, u32)> = table.iter().map(|(p, pp, _)| (*p, *pp)).collect();
    let pids = descendant_pids(std::process::id(), &pairs);
    let cpu0: u64 = pids.iter().filter_map(|&p| win::cpu_time(p)).sum();
    let t0 = std::time::Instant::now();
    std::thread::sleep(sample);
    let cpu1: u64 = pids.iter().filter_map(|&p| win::cpu_time(p)).sum();
    let wall = t0.elapsed().as_secs_f64();
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
    let cpu = (cpu1.saturating_sub(cpu0) as f64 / 1e7) / (wall * cores) * 100.0;
    let procs: Vec<ProcInfo> = pids
        .iter()
        .filter_map(|&pid| {
            let name = table.iter().find(|(p, _, _)| *p == pid)?.2.clone();
            let mb = win::private_bytes(pid)? as f64 / (1024.0 * 1024.0);
            Some(ProcInfo { pid, name, private_mb: mb })
        })
        .collect();
    let total = procs.iter().map(|p| p.private_mb).sum();
    (procs, total, cpu)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descendants_of_root() {
        let t = [(1, 0), (2, 1), (3, 1), (4, 3), (5, 0), (6, 5)];
        let mut d = descendant_pids(1, &t);
        d.sort();
        assert_eq!(d, vec![1, 2, 3, 4]);
    }

    #[test]
    fn cycle_does_not_hang() {
        let t = [(7, 8), (8, 7)];
        let mut d = descendant_pids(7, &t);
        d.sort();
        assert_eq!(d, vec![7, 8]);
    }
}
