//! Uygulamanın (ana süreç + tüm WebView2 alt süreçleri) anlık RAM/CPU ölçümü.

use std::collections::HashSet;
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

/// Görev Yöneticisi'ndeki "Bellek" ile aynı ölçüt: yalnızca sürece ÖZEL çalışma kümesi
/// (süreçler arası paylaşılan sayfalar sayılmaz => toplamda çift sayım olmaz).
#[cfg(windows)]
fn private_working_set(pid: u32) -> Option<u64> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::ProcessStatus::QueryWorkingSet;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ};
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid).ok()?;
        let mut buf: Vec<usize> = vec![0; 1 << 15];
        let mut result = None;
        for _ in 0..4 {
            let bytes = (buf.len() * std::mem::size_of::<usize>()) as u32;
            if QueryWorkingSet(h, buf.as_mut_ptr() as *mut _, bytes).is_ok() {
                let n = buf[0].min(buf.len() - 1);
                let private = buf[1..=n].iter().filter(|e| (**e >> 8) & 1 == 0).count();
                result = Some(private as u64 * 4096);
                break;
            }
            let need = buf[0] + 2048;
            buf = vec![0; need + 1];
        }
        let _ = CloseHandle(h);
        result
    }
}
#[cfg(not(windows))]
fn private_working_set(_: u32) -> Option<u64> {
    None
}

pub struct Metrics {
    sys: System,
    pid: Pid,
    known_pids: Vec<Pid>,
    last_full_scan: Option<Instant>,
}

#[derive(serde::Serialize, Clone, Copy)]
pub struct Sample {
    pub ram_mb: f64,
    pub cpu_percent: f32,
    pub processes: usize,
}

impl Metrics {
    pub fn new() -> Self {
        Self {
            sys: System::new(),
            pid: Pid::from_u32(std::process::id()),
            known_pids: Vec::new(),
            last_full_scan: None,
        }
    }

    pub fn sample(&mut self) -> Sample {
        // Tüm sistem süreçlerini yalnızca 10 sn'de bir tara; ara tık'larda sadece kendi PID ağacımızı güncelle
        // (200+ OS sürecini her 2 sn'de taramanın getirdiği CPU yükünü önler).
        let full_scan = self
            .last_full_scan
            .map_or(true, |t| t.elapsed() >= Duration::from_secs(10));

        if full_scan {
            self.sys.refresh_processes_specifics(
                ProcessesToUpdate::All,
                true,
                ProcessRefreshKind::nothing().with_memory().with_cpu(),
            );
            let mut tree: HashSet<Pid> = HashSet::from([self.pid]);
            loop {
                let before = tree.len();
                for (pid, p) in self.sys.processes() {
                    if p.parent().map_or(false, |pp| tree.contains(&pp)) {
                        tree.insert(*pid);
                    }
                }
                if tree.len() == before {
                    break;
                }
            }
            self.known_pids = tree.into_iter().collect();
            self.last_full_scan = Some(Instant::now());
        } else {
            self.sys.refresh_processes_specifics(
                ProcessesToUpdate::Some(&self.known_pids),
                true,
                ProcessRefreshKind::nothing().with_memory().with_cpu(),
            );
        }

        let (mut bytes, mut cpu, mut alive) = (0u64, 0f32, 0usize);
        for pid in &self.known_pids {
            if let Some(p) = self.sys.process(*pid) {
                bytes += private_working_set(pid.as_u32()).unwrap_or_else(|| p.memory());
                cpu += p.cpu_usage();
                alive += 1;
            }
        }
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
        Sample {
            ram_mb: (bytes as f64 / 1_048_576.0 * 10.0).round() / 10.0,
            cpu_percent: ((cpu / cores) * 10.0).round() / 10.0,
            processes: alive,
        }
    }
}
