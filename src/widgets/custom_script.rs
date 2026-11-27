use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CustomScriptOutput {
    pub primary: String,
    pub secondary: String,
    pub progress: Option<f32>,
    pub tooltip: String,
    pub last_error: Option<String>,
}

/// Parses either a JSON object (`primary`/`text`, `secondary`/`sub`, `progress` or `percent`,
/// `tooltip`) or plain 1-2 line text returned by a user PowerShell/CLI command.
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
            return CustomScriptOutput {
                primary,
                secondary,
                progress,
                tooltip,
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
        last_error: None,
    }
}

/// Executes a hidden single-line PowerShell script/CLI command cleanly (no console window flash).
pub fn run_custom_script_command(command: &str) -> CustomScriptOutput {
    let cmd = command.trim();
    if cmd.is_empty() {
        return CustomScriptOutput::default();
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let wrapped =
            format!("[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false); {cmd}");
        match Command::new("powershell")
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
        {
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
                last_error: Some(e.to_string()),
            },
        }
    }
    #[cfg(not(windows))]
    {
        CustomScriptOutput::default()
    }
}

/// Ready-to-copy prompt for any AI coding assistant (Claude, ChatGPT, Gemini, Antigravity, etc.)
/// to generate a working single-line PowerShell command for BBTaskbar's Custom Script Widget.
pub fn ai_widget_prompt(turkish: bool) -> &'static str {
    if turkish {
        r#"BBTaskbar (Windows 11) görev çubuğumdaki "Özel Komut / Script Widget" alanı için TEK SATIRLIK bir PowerShell komutu yaz.

Kurallar:
1. Çıktıyı mutlaka UTF-8 JSON olarak `ConvertTo-Json -Compress` ile yaz:
   {"primary":"Kısa Başlık (maks 16 kar)","secondary":"Alt bilgi (maks 20 kar)","progress":0.65,"tooltip":"Açılır kartta görünecek detay metni"}
2. `progress` opsiyoneldir (0.0 ile 1.0 arası sayı veya hiç koyma).
3. Komut < 2 saniyede bitmeli, hata durumunda sessizce `try/catch` ile okunur bir JSON dönmeli ve konsol girişi beklememeli.
4. Sadece BBTaskbar Ayarlar > Araçlar > Özel Komut kutusuna yapıştırılacak tek satırlık PowerShell komutunu ver (açıklamasız kopyalanabilir kod bloğu).

Örnek format:
try { $p=(Get-Counter '\Processor(_Total)\% Processor Time').CounterSamples[0].CookedValue; @{primary="CPU $([int]$p)%";secondary="16 Çekirdek";progress=[math]::Round($p/100,2);tooltip="Anlık işlemci"} | ConvertTo-Json -Compress } catch { '{"primary":"Err","secondary":"Tekrar dene"}' }

İstediğim Widget: [BURAYA NE ÖLÇMEK / GÖSTERMEK İSTEDİĞİNİ YAZ — örn: GitHub PR sayısı / Docker çalışan container sayısı / Döviz / API durumu / Riot sunucu pingi]"#
    } else {
        r#"Write a SINGLE-LINE PowerShell command for BBTaskbar's Custom Script Widget on Windows 11.

Rules:
1. Output UTF-8 JSON via `ConvertTo-Json -Compress` matching this schema:
   {"primary":"Short Title (<=16 chars)","secondary":"Subtitle (<=20 chars)","progress":0.65,"tooltip":"Detailed text shown inside the widget popover"}
2. `progress` is optional (float 0.0..1.0, or omit it).
3. Must finish in < 2 seconds, stay non-interactive, and wrap errors in `try/catch` returning clean JSON.
4. Return ONLY the ready-to-paste single-line PowerShell command.

Example:
try { $p=(Get-Counter '\Processor(_Total)\% Processor Time').CounterSamples[0].CookedValue; @{primary="CPU $([int]$p)%";secondary="Live Load";progress=[math]::Round($p/100,2);tooltip="Processor usage"} | ConvertTo-Json -Compress } catch { '{"primary":"Err","secondary":"Retry"}' }

Widget I want: [DESCRIBE WHAT YOU WANT HERE — e.g. Docker container count / Open GitHub PRs / Server ping / Steam friends online]"#
    }
}
