use crate::config::{CustomWidgetConfig, ScriptMode, ScriptShell};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CustomScriptOutput {
    pub primary: String,
    pub secondary: String,
    pub progress: Option<f32>,
    pub tooltip: String,
    pub state: Option<String>,
    pub color_hex: Option<String>,
    pub last_error: Option<String>,
}

/// Parses either a JSON object (`primary`/`text`, `secondary`/`sub`, `progress`/`percent`,
/// `tooltip`, `state`, `color`) or plain 1-2 line text returned by a user PowerShell/CLI command.
pub fn parse_custom_script_output(stdout: &str) -> CustomScriptOutput {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return CustomScriptOutput::default();
    }

    if trimmed.starts_with('{') {
        if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
            let primary = v
                .get("primary")
                .or_else(|| v.get("text"))
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let secondary = v
                .get("secondary")
                .or_else(|| v.get("sub"))
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let progress = v
                .get("progress")
                .and_then(|n| n.as_f64())
                .map(|n| (n as f32).clamp(0.0, 1.0))
                .or_else(|| {
                    v.get("percent")
                        .and_then(|n| n.as_f64())
                        .map(|p| ((p / 100.0) as f32).clamp(0.0, 1.0))
                });
            let tooltip = v
                .get("tooltip")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let state = v
                .get("state")
                .and_then(|s| s.as_str())
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty());
            let color_hex = v
                .get("color")
                .and_then(|s| s.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| s.starts_with('#'));
            return CustomScriptOutput {
                primary,
                secondary,
                progress,
                tooltip,
                state,
                color_hex,
                last_error: None,
            };
        }
    }

    let mut lines = trimmed.lines().map(str::trim).filter(|l| !l.is_empty());
    let primary = lines.next().unwrap_or("").to_string();
    let secondary = lines.next().unwrap_or("").to_string();
    CustomScriptOutput {
        primary,
        secondary,
        progress: None,
        tooltip: trimmed.to_string(),
        state: None,
        color_hex: None,
        last_error: None,
    }
}

/// Executes a hidden single-line PowerShell script/CLI command cleanly (no console window flash).
pub fn run_custom_script_command(command: &str) -> CustomScriptOutput {
    let cfg = CustomWidgetConfig {
        command: command.to_string(),
        ..Default::default()
    };
    run_custom_widget_command(&cfg)
}

/// Executes a configured custom widget command once under its selected shell (hidden window).
pub fn run_custom_widget_command(cfg: &CustomWidgetConfig) -> CustomScriptOutput {
    let cmd = cfg.command.trim();
    if cmd.is_empty() {
        return CustomScriptOutput::default();
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let out_res = match cfg.shell {
            ScriptShell::PowerShell => {
                let wrapped = format!(
                    "[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false); {cmd}"
                );
                Command::new("powershell")
                    .args([
                        "-NoProfile",
                        "-NonInteractive",
                        "-WindowStyle",
                        "Hidden",
                        "-Command",
                        &wrapped,
                    ])
                    .creation_flags(CREATE_NO_WINDOW)
                    .output()
            }
            ScriptShell::Cmd => Command::new("cmd")
                .args(["/C", cmd])
                .creation_flags(CREATE_NO_WINDOW)
                .output(),
            ScriptShell::Direct => {
                let mut parts = cmd.split_whitespace();
                if let Some(exe) = parts.next() {
                    let args: Vec<&str> = parts.collect();
                    Command::new(exe)
                        .args(args)
                        .creation_flags(CREATE_NO_WINDOW)
                        .output()
                } else {
                    return CustomScriptOutput::default();
                }
            }
        };

        match out_res {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                if out.status.success() && !stdout.is_empty() {
                    parse_custom_script_output(&stdout)
                } else {
                    CustomScriptOutput {
                        primary: "Script Err".into(),
                        secondary: if stderr.is_empty() {
                            format!("Exit {:?}", out.status.code())
                        } else {
                            stderr.lines().next().unwrap_or("Error").to_string()
                        },
                        progress: None,
                        tooltip: if stderr.is_empty() {
                            stdout
                        } else {
                            stderr.clone()
                        },
                        state: Some("danger".into()),
                        color_hex: None,
                        last_error: Some(if stderr.is_empty() {
                            "Empty stdout".into()
                        } else {
                            stderr
                        }),
                    }
                }
            }
            Err(e) => CustomScriptOutput {
                primary: "Script Err".into(),
                secondary: e.to_string(),
                progress: None,
                tooltip: e.to_string(),
                state: Some("danger".into()),
                color_hex: None,
                last_error: Some(e.to_string()),
            },
        }
    }
    #[cfg(not(windows))]
    {
        let _ = cfg;
        CustomScriptOutput::default()
    }
}

/// Manages long-lived JSONL streaming script workers (`ScriptMode::Stream`) bound to a Win32
/// Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` so zero orphan children survive exit.
pub struct ScriptStreamManager {
    tx: Sender<(String, CustomScriptOutput)>,
    wake: Arc<dyn Fn() + Send + Sync>,
    active_cmds: HashMap<String, String>,
    stop_flags: Arc<Mutex<HashMap<String, Arc<std::sync::atomic::AtomicBool>>>>,
    #[cfg(windows)]
    job_raw: usize,
}

impl ScriptStreamManager {
    pub fn new(
        tx: Sender<(String, CustomScriptOutput)>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        #[cfg(windows)]
        let job_raw = unsafe { create_kill_on_close_job() };
        Self {
            tx,
            wake,
            active_cmds: HashMap::new(),
            stop_flags: Arc::new(Mutex::new(HashMap::new())),
            #[cfg(windows)]
            job_raw,
        }
    }

    pub fn sync_configs(&mut self, configs: &[CustomWidgetConfig]) {
        let mut desired: HashMap<String, &CustomWidgetConfig> = HashMap::new();
        for c in configs {
            if c.mode == ScriptMode::Stream && !c.command.trim().is_empty() {
                desired.insert(c.id.clone(), c);
            }
        }

        let to_remove: Vec<String> = self
            .active_cmds
            .iter()
            .filter(|(id, cmd)| desired.get(*id).is_none_or(|c| c.command != **cmd))
            .map(|(id, _)| id.clone())
            .collect();

        for id in to_remove {
            self.active_cmds.remove(&id);
            if let Ok(mut flags) = self.stop_flags.lock() {
                if let Some(flag) = flags.remove(&id) {
                    flag.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
        }

        for (id, cfg) in desired {
            if self.active_cmds.contains_key(&id) {
                continue;
            }
            self.active_cmds.insert(id.clone(), cfg.command.clone());
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            if let Ok(mut flags) = self.stop_flags.lock() {
                flags.insert(id.clone(), Arc::clone(&stop));
            }
            let cfg_cl = cfg.clone();
            let tx = self.tx.clone();
            let wake = Arc::clone(&self.wake);
            #[cfg(windows)]
            let job_raw = self.job_raw;

            std::thread::Builder::new()
                .name(format!("bt-stream-{}", id))
                .spawn(move || {
                    run_stream_loop(
                        cfg_cl,
                        stop,
                        tx,
                        wake,
                        #[cfg(windows)]
                        job_raw,
                    );
                })
                .ok();
        }
    }
}

impl Drop for ScriptStreamManager {
    fn drop(&mut self) {
        if let Ok(mut flags) = self.stop_flags.lock() {
            for (_, flag) in flags.drain() {
                flag.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
        #[cfg(windows)]
        if self.job_raw != 0 {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(
                    windows::Win32::Foundation::HANDLE(self.job_raw as *mut core::ffi::c_void),
                );
            }
            self.job_raw = 0;
        }
    }
}

#[cfg(windows)]
unsafe fn create_kill_on_close_job() -> usize {
    use windows::Win32::System::JobObjects::{
        CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    let Ok(job) = CreateJobObjectW(None, None) else {
        return 0;
    };
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let _ = SetInformationJobObject(
        job,
        JobObjectExtendedLimitInformation,
        &info as *const _ as *const core::ffi::c_void,
        std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
    );
    job.0 as usize
}

fn run_stream_loop(
    cfg: CustomWidgetConfig,
    stop: Arc<std::sync::atomic::AtomicBool>,
    tx: Sender<(String, CustomScriptOutput)>,
    wake: Arc<dyn Fn() + Send + Sync>,
    #[cfg(windows)] job_raw: usize,
) {
    #[cfg(windows)]
    {
        use std::io::{BufRead, BufReader};
        use std::os::windows::io::AsRawHandle;
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let mut cmd = match cfg.shell {
            ScriptShell::PowerShell => {
                let wrapped = format!(
                    "[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false); {}",
                    cfg.command
                );
                let mut c = Command::new("powershell");
                c.args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-WindowStyle",
                    "Hidden",
                    "-Command",
                    &wrapped,
                ]);
                c
            }
            ScriptShell::Cmd => {
                let mut c = Command::new("cmd");
                c.args(["/C", &cfg.command]);
                c
            }
            ScriptShell::Direct => {
                let mut parts = cfg.command.split_whitespace();
                let Some(exe) = parts.next() else {
                    return;
                };
                let args: Vec<&str> = parts.collect();
                let mut c = Command::new(exe);
                c.args(args);
                c
            }
        };
        cmd.stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);

        if let Ok(mut child) = cmd.spawn() {
            if job_raw != 0 {
                unsafe {
                    use windows::Win32::System::JobObjects::AssignProcessToJobObject;
                    let job = windows::Win32::Foundation::HANDLE(job_raw as *mut core::ffi::c_void);
                    let proc_h = windows::Win32::Foundation::HANDLE(child.as_raw_handle());
                    let _ = AssignProcessToJobObject(job, proc_h);
                }
            }
            if let Some(stdout) = child.stdout.take() {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    if stop.load(std::sync::atomic::Ordering::Relaxed) {
                        break;
                    }
                    let parsed = parse_custom_script_output(&line);
                    if !parsed.primary.is_empty() {
                        let _ = tx.send((cfg.id.clone(), parsed));
                        wake();
                    }
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (cfg, stop, tx, wake);
    }
}

/// Ready-to-copy prompt for any AI coding assistant (Claude, ChatGPT, Gemini, Antigravity, etc.)
/// to generate a working single-line PowerShell command for BBTaskbar's Custom Script Widget.
pub fn ai_widget_prompt(turkish: bool) -> &'static str {
    if turkish {
        r##"BBTaskbar (Windows 11) görev çubuğumdaki "Özel Komut / Script Widget" alanı için TEK SATIRLIK bir PowerShell komutu yaz.

Kurallar:
1. Çıktıyı mutlaka UTF-8 JSON olarak `ConvertTo-Json -Compress` ile yaz:
   {"primary":"Kısa Başlık (maks 16 kar)","secondary":"Alt bilgi (maks 20 kar)","progress":0.65,"state":"ok","color":"#22C55E","tooltip":"Açılır kartta görünecek detay metni"}
2. `progress` (0.0..1.0), `state` ("ok"|"warn"|"danger") ve `color` (#RRGGBB) opsiyoneldir.
3. Komut < 2 saniyede bitmeli, hata durumunda sessizce `try/catch` ile okunur bir JSON dönmeli ve konsol girişi beklememeli.
4. Sadece BBTaskbar Ayarlar > Araçlar > Özel Komut kutusuna yapıştırılacak tek satırlık PowerShell komutunu ver (açıklamasız kopyalanabilir kod bloğu).

Örnek format:
try { $p=(Get-Counter '\Processor(_Total)\% Processor Time').CounterSamples[0].CookedValue; @{primary="CPU $([int]$p)%";secondary="16 Çekirdek";progress=[math]::Round($p/100,2);state=if($p -gt 80){"warn"}else{"ok"};tooltip="Anlık işlemci"} | ConvertTo-Json -Compress } catch { '{"primary":"Err","secondary":"Tekrar dene","state":"danger"}' }

İstediğim Widget: [BURAYA NE ÖLÇMEK / GÖSTERMEK İSTEDİĞİNİ YAZ — örn: GitHub PR sayısı / Docker çalışan container sayısı / Stripe MRR / Gmail okunmamış / Riot sunucu pingi]"##
    } else {
        r##"Write a SINGLE-LINE PowerShell command for BBTaskbar's Custom Script Widget on Windows 11.

Rules:
1. Output UTF-8 JSON via `ConvertTo-Json -Compress` matching this schema:
   {"primary":"Short Title (<=16 chars)","secondary":"Subtitle (<=20 chars)","progress":0.65,"state":"ok","color":"#22C55E","tooltip":"Detailed text shown inside the widget popover"}
2. `progress` (0.0..1.0), `state` ("ok"|"warn"|"danger"), and `color` (#RRGGBB) are optional.
3. Must finish in < 2 seconds, stay non-interactive, and wrap errors in `try/catch` returning clean JSON.
4. Return ONLY the ready-to-paste single-line PowerShell command.

Example:
try { $p=(Get-Counter '\Processor(_Total)\% Processor Time').CounterSamples[0].CookedValue; @{primary="CPU $([int]$p)%";secondary="Live Load";progress=[math]::Round($p/100,2);state=if($p -gt 80){"warn"}else{"ok"};tooltip="Processor usage"} | ConvertTo-Json -Compress } catch { '{"primary":"Err","secondary":"Retry","state":"danger"}' }

Widget I want: [DESCRIBE WHAT YOU WANT HERE — e.g. Docker container count / Open GitHub PRs / Stripe balance / Gmail unread / Server ping]"##
    }
}
