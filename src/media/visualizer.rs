use rustfft::{num_complex::Complex, FftPlanner};
use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::Duration;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
};

const FFT_LEN: usize = 2048;

#[derive(Debug, Clone, Default)]
pub struct VisualizerSnapshot {
    pub bars: Vec<f32>,
    pub has_content: bool,
}

pub struct AudioVisualizer {
    snapshot: Arc<RwLock<VisualizerSnapshot>>,
    enabled: Arc<AtomicBool>,
    bar_count: Arc<AtomicUsize>,
    sensitivity: Arc<AtomicI32>,
    peak_level: Arc<AtomicI32>,
    centered: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
}

impl AudioVisualizer {
    pub fn start(on_frame: Arc<dyn Fn() + Send + Sync>) -> Self {
        let snapshot = Arc::new(RwLock::new(VisualizerSnapshot::default()));
        let enabled = Arc::new(AtomicBool::new(false));
        let bar_count = Arc::new(AtomicUsize::new(10));
        let sensitivity = Arc::new(AtomicI32::new(2));
        let peak_level = Arc::new(AtomicI32::new(2));
        let centered = Arc::new(AtomicBool::new(true));
        let stop = Arc::new(AtomicBool::new(false));
        let active = Arc::new(AtomicBool::new(false));

        let snap_c = Arc::clone(&snapshot);
        let en_c = Arc::clone(&enabled);
        let bc_c = Arc::clone(&bar_count);
        let sens_c = Arc::clone(&sensitivity);
        let peak_c = Arc::clone(&peak_level);
        let ctr_c = Arc::clone(&centered);
        let stop_c = Arc::clone(&stop);
        let act_c = Arc::clone(&active);

        thread::Builder::new()
            .name("bt-visualizer".into())
            .spawn(move || {
                visualizer_loop(
                    snap_c, en_c, act_c, bc_c, sens_c, peak_c, ctr_c, stop_c, on_frame,
                );
            })
            .ok();

        Self {
            snapshot,
            enabled,
            bar_count,
            sensitivity,
            peak_level,
            centered,
            stop,
            active,
        }
    }

    /// Whether anything on screen currently shows the spectrum (a Media widget with a
    /// playing session). While inactive the loopback capture is closed entirely, so an
    /// idle desktop costs no audio-capture or FFT work at all.
    pub fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::Relaxed);
    }

    pub fn configure(
        &self,
        enabled: bool,
        bar_count: usize,
        sensitivity: i32,
        peak_level: i32,
        centered: bool,
    ) {
        self.enabled.store(enabled, Ordering::Relaxed);
        self.bar_count
            .store(bar_count.clamp(4, 32), Ordering::Relaxed);
        self.sensitivity
            .store(sensitivity.clamp(1, 3), Ordering::Relaxed);
        self.peak_level
            .store(peak_level.clamp(1, 3), Ordering::Relaxed);
        self.centered.store(centered, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> VisualizerSnapshot {
        self.snapshot.read().map(|s| s.clone()).unwrap_or_default()
    }
}

impl Drop for AudioVisualizer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[allow(clippy::too_many_arguments)]
fn visualizer_loop(
    snapshot: Arc<RwLock<VisualizerSnapshot>>,
    enabled: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    bar_count: Arc<AtomicUsize>,
    sensitivity: Arc<AtomicI32>,
    peak_level: Arc<AtomicI32>,
    centered: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    on_frame: Arc<dyn Fn() + Send + Sync>,
) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(FFT_LEN);
    let hann: Vec<f32> = (0..FFT_LEN)
        .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_LEN as f32 - 1.0)).cos()))
        .collect();
    let mut ring = vec![0.0f32; FFT_LEN];
    let mut ring_pos = 0usize;
    let mut smoothed = [0.0f32; 32];

    while !stop.load(Ordering::Relaxed) {
        let wanted = || enabled.load(Ordering::Relaxed) && active.load(Ordering::Relaxed);
        if !wanted() {
            if let Ok(mut guard) = snapshot.write() {
                if guard.has_content {
                    guard.bars.fill(0.0);
                    guard.has_content = false;
                    on_frame();
                }
            }
            thread::sleep(Duration::from_millis(250));
            continue;
        }

        // Open WASAPI loopback capture on default render device
        let Ok(mut cap) = (unsafe { LoopbackCapture::open() }) else {
            thread::sleep(Duration::from_millis(1000));
            continue;
        };

        let mut silent_ticks = 0u32;
        while !stop.load(Ordering::Relaxed) && wanted() {
            let samples = unsafe { cap.read_mono_samples() };
            let mut max_abs = 0.0f32;
            for s in samples {
                let a = s.abs();
                if a > max_abs {
                    max_abs = a;
                }
                ring[ring_pos] = s;
                ring_pos = (ring_pos + 1) % FFT_LEN;
            }

            if max_abs < 0.0005 {
                silent_ticks = silent_ticks.saturating_add(1);
                if silent_ticks > 20 {
                    // Audio is silent: decay bars once to 0 and sleep without firing UI redraws (0% GPU idle)
                    if let Ok(mut guard) = snapshot.write() {
                        if guard.has_content {
                            let n = bar_count.load(Ordering::Relaxed);
                            guard.bars.resize(n, 0.0);
                            guard.bars.fill(0.0);
                            guard.has_content = false;
                            on_frame();
                        }
                    }
                    thread::sleep(Duration::from_millis(120));
                    continue;
                }
            } else {
                silent_ticks = 0;
            }

            let n_bars = bar_count.load(Ordering::Relaxed).clamp(4, 32);
            let sens = sensitivity.load(Ordering::Relaxed);
            let peak_lvl = peak_level.load(Ordering::Relaxed);
            let is_centered = centered.load(Ordering::Relaxed);

            let raw_bars = compute_fft_bars(
                &ring,
                ring_pos,
                &hann,
                fft.as_ref(),
                n_bars,
                sens,
                peak_lvl,
                is_centered,
            );
            for i in 0..n_bars {
                let target = raw_bars[i];
                let coeff = if target > smoothed[i] { 0.55 } else { 0.25 };
                smoothed[i] = smoothed[i] + (target - smoothed[i]) * coeff;
            }

            let visible = smoothed[..n_bars].iter().any(|&v| v > 0.015);
            let mut was_visible = false;
            if let Ok(mut guard) = snapshot.write() {
                was_visible = guard.has_content;
                guard.bars = smoothed[..n_bars].to_vec();
                guard.has_content = visible;
            }
            // Only wake the UI when there is something to draw (or to clear). Near-silent
            // streams (an app holding an open but quiet session) used to trigger a full
            // dock refresh 30x per second for bars that rendered as nothing.
            if visible || was_visible {
                on_frame();
                thread::sleep(Duration::from_millis(33)); // ~30 FPS only while audio plays
            } else {
                thread::sleep(Duration::from_millis(120));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn compute_fft_bars(
    ring: &[f32],
    ring_pos: usize,
    hann: &[f32],
    fft: &dyn rustfft::Fft<f32>,
    bar_count: usize,
    sensitivity: i32,
    peak_level: i32,
    centered: bool,
) -> Vec<f32> {
    let n = ring.len().min(hann.len());
    let mut buf = vec![Complex::new(0.0f32, 0.0f32); n];
    for i in 0..n {
        let s = ring[(ring_pos + i) % n];
        buf[i].re = s * hann[i];
    }
    fft.process(&mut buf);

    let half = n / 2;
    let sens_gain = match sensitivity {
        1 => 0.7,
        3 => 1.8,
        _ => 1.15,
    };
    let peak_div = match peak_level {
        1 => 0.35,
        3 => 1.0,
        _ => 0.65,
    };

    let logical_bars = if centered {
        bar_count.div_ceil(2)
    } else {
        bar_count
    };
    let mut vals = Vec::with_capacity(logical_bars);
    for b in 0..logical_bars {
        let lo = 2 + (half - 2) * b * b / (logical_bars * logical_bars).max(1);
        let hi = (2 + (half - 2) * (b + 1) * (b + 1) / (logical_bars * logical_bars).max(1))
            .max(lo + 1)
            .min(half);
        let mut mag = 0.0f32;
        for bin in &buf[lo..hi] {
            let m = bin.norm() / (n as f32 * 0.25);
            if m > mag {
                mag = m;
            }
        }
        let val = ((mag * sens_gain) / peak_div).sqrt().clamp(0.0, 1.0);
        vals.push(val);
    }

    if !centered {
        return vals;
    }

    let mut out = vec![0.0f32; bar_count];
    for (i, slot) in out.iter_mut().enumerate().take(bar_count) {
        let dist = ((i as f32) - ((bar_count as f32 - 1.0) * 0.5)).abs();
        let idx = (dist as usize).min(vals.len().saturating_sub(1));
        *slot = vals[idx];
    }
    out
}

struct LoopbackCapture {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    channels: usize,
    is_float: bool,
}

impl LoopbackCapture {
    unsafe fn open() -> Result<Self, ()> {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|_| ())?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|_| ())?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(|_| ())?;
        let fmt_ptr: *mut WAVEFORMATEX = client.GetMixFormat().map_err(|_| ())?;
        if fmt_ptr.is_null() {
            return Err(());
        }
        let fmt = *fmt_ptr;
        let channels = fmt.nChannels.max(1) as usize;
        // WAVE_FORMAT_IEEE_FLOAT = 3, WAVE_FORMAT_EXTENSIBLE = 0xFFFE (usually float in shared mode)
        let is_float = fmt.wFormatTag == 3 || fmt.wFormatTag == 0xFFFE;
        let init_res = client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            500_000, // 50ms buffer
            0,
            fmt_ptr,
            None,
        );
        CoTaskMemFree(Some(fmt_ptr as *const _));
        init_res.map_err(|_| ())?;

        let capture: IAudioCaptureClient = client.GetService().map_err(|_| ())?;
        client.Start().map_err(|_| ())?;
        Ok(Self {
            client,
            capture,
            channels,
            is_float,
        })
    }

    unsafe fn read_mono_samples(&mut self) -> Vec<f32> {
        let mut out = Vec::new();
        while let Ok(pkt_len) = self.capture.GetNextPacketSize() {
            if pkt_len == 0 {
                break;
            }
            let mut data_ptr: *mut u8 = std::ptr::null_mut();
            let mut num_frames = 0u32;
            let mut flags = 0u32;
            if self
                .capture
                .GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)
                .is_err()
            {
                break;
            }
            let silent = (flags & 0x2) != 0; // AUDCLNT_BUFFERFLAGS_SILENT
            if silent || data_ptr.is_null() {
                out.extend(std::iter::repeat_n(0.0f32, num_frames as usize));
            } else if self.is_float {
                let floats = std::slice::from_raw_parts(
                    data_ptr as *const f32,
                    num_frames as usize * self.channels,
                );
                for frame in floats.chunks(self.channels) {
                    let sum: f32 = frame.iter().sum();
                    out.push(sum / self.channels as f32);
                }
            } else {
                let ints = std::slice::from_raw_parts(
                    data_ptr as *const i16,
                    num_frames as usize * self.channels,
                );
                for frame in ints.chunks(self.channels) {
                    let sum: f32 = frame.iter().map(|&x| x as f32 / 32768.0).sum();
                    out.push(sum / self.channels as f32);
                }
            }
            let _ = self.capture.ReleaseBuffer(num_frames);
        }
        out
    }
}

impl Drop for LoopbackCapture {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}
