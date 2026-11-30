use std::collections::HashMap;
use std::time::Instant;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

#[derive(Debug, Clone, Default)]
pub struct TopProcessStats {
    pub top_cpu_name: String,
    pub top_cpu_percent: f32,
    pub top_ram_name: String,
    pub top_ram_mb: u64,
    pub top_cpu_list: Vec<(String, u32, f32)>,
    pub top_ram_list: Vec<(String, u32, u64)>,
}

pub fn format_ram_mb(mb: u64) -> String {
    if mb >= 1024 {
        format!("{:.1} GB", mb as f64 / 1024.0)
    } else {
        format!("{mb} MB")
    }
}

pub fn format_ram_compact(mb: u64) -> String {
    if mb >= 1024 {
        format!("{:.1}G", mb as f64 / 1024.0)
    } else {
        format!("{mb}M")
    }
}

pub struct ProcessSampler {
    prev_times: HashMap<u32, u64>,
    last_sample: Instant,
}

impl Default for ProcessSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl ProcessSampler {
    pub fn new() -> Self {
        Self {
            prev_times: HashMap::new(),
            last_sample: Instant::now(),
        }
    }

    pub fn sample(&mut self) -> TopProcessStats {
        let mut out = TopProcessStats::default();
        let elapsed_100ns = (self.last_sample.elapsed().as_secs_f64() * 10_000_000.0).max(1.0);
        self.last_sample = Instant::now();
        let logical_cpus = std::thread::available_parallelism()
            .map(|n| n.get() as f64)
            .unwrap_or(4.0);

        let mut next_times = HashMap::new();
        let mut cpu_entries: Vec<(String, u32, f32)> = Vec::new();
        let mut ram_entries: Vec<(String, u32, u64)> = Vec::new();

        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return out;
            };
            let mut pe = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };

            if Process32FirstW(snap, &mut pe).is_ok() {
                loop {
                    let pid = pe.th32ProcessID;
                    if pid > 4 {
                        let end = pe
                            .szExeFile
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(pe.szExeFile.len());
                        let name = String::from_utf16_lossy(&pe.szExeFile[..end])
                            .trim_end_matches(".exe")
                            .to_string();

                        if let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
                        {
                            let mut pmc = PROCESS_MEMORY_COUNTERS {
                                cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                                ..Default::default()
                            };
                            if GetProcessMemoryInfo(proc, &mut pmc, pmc.cb).is_ok() {
                                let mb = (pmc.WorkingSetSize / (1024 * 1024)) as u64;
                                if mb > out.top_ram_mb {
                                    out.top_ram_mb = mb;
                                    out.top_ram_name = name.clone();
                                }
                                if mb > 0 {
                                    ram_entries.push((name.clone(), pid, mb));
                                }
                            }

                            let (mut cr, mut ex, mut kt, mut ut) = Default::default();
                            if GetProcessTimes(proc, &mut cr, &mut ex, &mut kt, &mut ut).is_ok() {
                                let total = (((kt.dwHighDateTime as u64) << 32)
                                    | kt.dwLowDateTime as u64)
                                    + (((ut.dwHighDateTime as u64) << 32)
                                        | ut.dwLowDateTime as u64);
                                if let Some(&prev) = self.prev_times.get(&pid) {
                                    let delta = total.saturating_sub(prev) as f64;
                                    let pct = ((delta / elapsed_100ns) / logical_cpus * 100.0)
                                        .clamp(0.0, 100.0)
                                        as f32;
                                    if pct > out.top_cpu_percent {
                                        out.top_cpu_percent = pct;
                                        out.top_cpu_name = name.clone();
                                    }
                                    if pct > 0.05 {
                                        cpu_entries.push((name.clone(), pid, pct));
                                    }
                                }
                                next_times.insert(pid, total);
                            }
                            let _ = CloseHandle(proc);
                        }
                    }

                    if Process32NextW(snap, &mut pe).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }

        cpu_entries.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
        cpu_entries.truncate(5);
        ram_entries.sort_by_key(|a| std::cmp::Reverse(a.2));
        ram_entries.truncate(5);
        out.top_cpu_list = cpu_entries;
        out.top_ram_list = ram_entries;
        self.prev_times = next_times;
        out
    }
}
