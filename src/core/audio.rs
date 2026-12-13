use crate::core::config::SoundPreset;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const SAMPLE_RATE: u32 = 44_100;

static SAMPLE_CACHE: OnceLock<Mutex<HashMap<&'static str, Vec<f32>>>> = OnceLock::new();

fn build_wav(samples: &[f32], volume: f32) -> Vec<u8> {
    let vol = volume.clamp(0.0, 1.5);
    let data_len = (samples.len() * 2) as u32;
    let file_len = 36 + data_len;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&file_len.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for &s in samples {
        let clamped = ((s * vol).clamp(-0.96, 0.96) * 32767.0) as i16;
        out.extend_from_slice(&clamped.to_le_bytes());
    }
    out
}

fn append_tone(buf: &mut Vec<f32>, freq0: f32, freq1: f32, dur_sec: f32, amp: f32, harm2: f32) {
    let n = (dur_sec * SAMPLE_RATE as f32) as usize;
    let mut phase = 0.0f32;
    for i in 0..n {
        let t = i as f32 / n.max(1) as f32;
        let freq = freq0 + (freq1 - freq0) * t;
        phase += 2.0 * std::f32::consts::PI * freq / SAMPLE_RATE as f32;
        let env = (1.0 - t).powf(1.6) * (t * 24.0).min(1.0);
        let s = (phase.sin() + harm2 * (phase * 2.0).sin()) * env * amp;
        buf.push(s);
    }
}

fn mix_soft_bell(
    buf: &mut Vec<f32>,
    start_sec: f32,
    freq: f32,
    dur_sec: f32,
    amp: f32,
    overtone2: f32,
    overtone3: f32,
) {
    let start_idx = (start_sec * SAMPLE_RATE as f32) as usize;
    let n = (dur_sec * SAMPLE_RATE as f32) as usize;
    let needed = start_idx + n;
    if buf.len() < needed {
        buf.resize(needed, 0.0);
    }
    let attack_samples = (0.009 * SAMPLE_RATE as f32).max(1.0);
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE as f32;
        let frac = i as f32 / n.max(1) as f32;
        // Smooth cosine attack to eliminate any click
        let attack = if (i as f32) < attack_samples {
            0.5 * (1.0 - (std::f32::consts::PI * (i as f32 / attack_samples)).cos())
        } else {
            1.0
        };
        let decay_fund = (-t * (5.2 / dur_sec.max(0.08))).exp() * (1.0 - frac).powf(0.5);
        let decay_h2 = (-t * (14.0 / dur_sec.max(0.08))).exp();
        let decay_h3 = (-t * (24.0 / dur_sec.max(0.08))).exp();
        let w = 2.0 * std::f32::consts::PI * freq * t;
        let sample = (w.sin() * decay_fund
            + overtone2 * (2.0 * w).sin() * decay_h2
            + overtone3 * (3.0 * w).sin() * decay_h3)
            * attack
            * amp;
        buf[start_idx + i] += sample;
    }
}

fn mix_soft_glide(
    buf: &mut Vec<f32>,
    start_sec: f32,
    freq0: f32,
    freq1: f32,
    dur_sec: f32,
    amp: f32,
) {
    let start_idx = (start_sec * SAMPLE_RATE as f32) as usize;
    let n = (dur_sec * SAMPLE_RATE as f32) as usize;
    let needed = start_idx + n;
    if buf.len() < needed {
        buf.resize(needed, 0.0);
    }
    let attack_samples = (0.008 * SAMPLE_RATE as f32).max(1.0);
    let mut phase = 0.0f32;
    for i in 0..n {
        let frac = i as f32 / n.max(1) as f32;
        let ease = 1.0 - (1.0 - frac).powf(2.2);
        let freq = freq0 + (freq1 - freq0) * ease;
        phase += 2.0 * std::f32::consts::PI * freq / SAMPLE_RATE as f32;
        let attack = if (i as f32) < attack_samples {
            0.5 * (1.0 - (std::f32::consts::PI * (i as f32 / attack_samples)).cos())
        } else {
            1.0
        };
        let env = (1.0 - frac).powf(1.8) * attack;
        buf[start_idx + i] += phase.sin() * env * amp;
    }
}

fn mix_harsh_buzz(
    buf: &mut Vec<f32>,
    start_sec: f32,
    freq0: f32,
    freq1: f32,
    dur_sec: f32,
    amp: f32,
    square_mix: f32,
) {
    let start_idx = (start_sec * SAMPLE_RATE as f32) as usize;
    let n = (dur_sec * SAMPLE_RATE as f32) as usize;
    let needed = start_idx + n;
    if buf.len() < needed {
        buf.resize(needed, 0.0);
    }
    let mut phase = 0.0f32;
    for i in 0..n {
        let frac = i as f32 / n.max(1) as f32;
        let freq = freq0 + (freq1 - freq0) * frac;
        phase += 2.0 * std::f32::consts::PI * freq / SAMPLE_RATE as f32;
        let sine = phase.sin();
        let sq = if sine >= 0.0 { 1.0 } else { -1.0 };
        let saw = ((phase / (2.0 * std::f32::consts::PI)).fract() * 2.0) - 1.0;
        let wave = sine * (1.0 - square_mix) + (sq * 0.55 + saw * 0.45) * square_mix;
        let attack = (frac * 35.0).min(1.0);
        let release = ((1.0 - frac) * 14.0).min(1.0);
        buf[start_idx + i] += wave * attack * release * amp;
    }
}

fn generate_preset_samples(preset: SoundPreset) -> Vec<f32> {
    let mut samples = Vec::new();
    match preset {
        SoundPreset::None => return Vec::new(),
        SoundPreset::SoftGlass => {
            mix_soft_bell(&mut samples, 0.0, 698.46, 0.44, 0.30, 0.16, 0.05);
            mix_soft_bell(&mut samples, 0.015, 1046.50, 0.42, 0.22, 0.12, 0.03);
            mix_soft_bell(&mut samples, 0.025, 1396.91, 0.32, 0.09, 0.04, 0.0);
        }
        SoundPreset::IosNote => {
            mix_soft_bell(&mut samples, 0.0, 783.99, 0.36, 0.36, 0.24, 0.07);
            mix_soft_bell(&mut samples, 0.008, 1567.98, 0.16, 0.09, 0.0, 0.0);
        }
        SoundPreset::IosTriTone => {
            mix_soft_bell(&mut samples, 0.0, 587.33, 0.24, 0.26, 0.18, 0.05);
            mix_soft_bell(&mut samples, 0.095, 783.99, 0.26, 0.28, 0.18, 0.05);
            mix_soft_bell(&mut samples, 0.19, 987.77, 0.38, 0.30, 0.15, 0.04);
        }
        SoundPreset::SoftDroplet => {
            mix_soft_glide(&mut samples, 0.0, 480.0, 920.0, 0.11, 0.34);
            mix_soft_bell(&mut samples, 0.04, 1174.66, 0.22, 0.14, 0.06, 0.0);
        }
        SoundPreset::WarmMarimba => {
            mix_soft_bell(&mut samples, 0.0, 523.25, 0.26, 0.32, 0.22, 0.04);
            mix_soft_bell(&mut samples, 0.085, 783.99, 0.36, 0.30, 0.18, 0.04);
        }
        SoundPreset::SoftPop => {
            mix_soft_glide(&mut samples, 0.0, 220.0, 460.0, 0.075, 0.38);
        }
        SoundPreset::VelvetChime => {
            // Dreamy warm major-9th soft bloom (C5 + E5 + G5 + D6)
            mix_soft_bell(&mut samples, 0.0, 523.25, 0.48, 0.20, 0.08, 0.0);
            mix_soft_bell(&mut samples, 0.03, 659.25, 0.45, 0.18, 0.08, 0.0);
            mix_soft_bell(&mut samples, 0.06, 783.99, 0.44, 0.18, 0.06, 0.0);
            mix_soft_bell(&mut samples, 0.09, 1174.66, 0.42, 0.12, 0.04, 0.0);
        }
        SoundPreset::SilkBell => {
            // High delicate celesta/harp pluck
            mix_soft_bell(&mut samples, 0.0, 1318.51, 0.36, 0.26, 0.14, 0.04);
            mix_soft_bell(&mut samples, 0.06, 1760.0, 0.34, 0.20, 0.10, 0.02);
        }
        SoundPreset::AlertBuzzer => {
            // Unpleasant grating low-mid buzzer (two harsh bursts)
            mix_harsh_buzz(&mut samples, 0.0, 165.0, 152.0, 0.14, 0.42, 0.78);
            mix_harsh_buzz(&mut samples, 0.0, 233.0, 220.0, 0.14, 0.24, 0.65);
            mix_harsh_buzz(&mut samples, 0.17, 155.0, 140.0, 0.16, 0.42, 0.80);
        }
        SoundPreset::DangerSiren => {
            // Urgent rising/falling alarm pulse
            mix_harsh_buzz(&mut samples, 0.0, 620.0, 1280.0, 0.14, 0.36, 0.45);
            mix_harsh_buzz(&mut samples, 0.14, 1280.0, 620.0, 0.14, 0.36, 0.45);
        }
        SoundPreset::AlarmDoubleBeep => {
            // Crisp sharp medical/warning double beep
            mix_harsh_buzz(&mut samples, 0.0, 1760.0, 1760.0, 0.08, 0.34, 0.25);
            mix_harsh_buzz(&mut samples, 0.115, 1760.0, 1760.0, 0.09, 0.36, 0.25);
        }
        SoundPreset::AcidHiss => {
            // Harsh dissonant metallic glitch chirp (for poison/bleed/corrupting blood)
            mix_harsh_buzz(&mut samples, 0.0, 920.0, 410.0, 0.11, 0.32, 0.85);
            mix_harsh_buzz(&mut samples, 0.02, 1310.0, 680.0, 0.11, 0.26, 0.90);
            mix_harsh_buzz(&mut samples, 0.12, 540.0, 270.0, 0.10, 0.30, 0.80);
        }
        SoundPreset::LowDread => {
            // Ominous dark tritone horn rumble
            mix_harsh_buzz(&mut samples, 0.0, 110.0, 98.0, 0.30, 0.48, 0.55);
            mix_harsh_buzz(&mut samples, 0.0, 155.56, 142.0, 0.30, 0.34, 0.50);
        }
        SoundPreset::StaticZap => {
            // Sharp electric crackle/zap burst
            mix_harsh_buzz(&mut samples, 0.0, 2400.0, 320.0, 0.06, 0.38, 0.92);
            mix_harsh_buzz(&mut samples, 0.05, 1850.0, 480.0, 0.07, 0.34, 0.92);
            mix_harsh_buzz(&mut samples, 0.11, 2900.0, 620.0, 0.05, 0.28, 0.95);
        }
        SoundPreset::NeonDing => {
            append_tone(&mut samples, 880.0, 880.0, 0.09, 0.42, 0.25);
            append_tone(&mut samples, 1318.5, 1324.0, 0.20, 0.46, 0.22);
        }
        SoundPreset::ArcadeUp => {
            for f in [523.25, 659.25, 783.99, 1046.5] {
                append_tone(&mut samples, f, f * 1.01, 0.065, 0.38, 0.35);
            }
        }
        SoundPreset::CyberBlip => {
            append_tone(&mut samples, 440.0, 1180.0, 0.12, 0.45, 0.30);
            append_tone(&mut samples, 1180.0, 987.77, 0.10, 0.36, 0.20);
        }
        SoundPreset::AnimeSparkle => {
            for f in [1174.66, 1567.98, 2093.0] {
                append_tone(&mut samples, f, f, 0.08, 0.35, 0.40);
            }
        }
        SoundPreset::BassThump => {
            append_tone(&mut samples, 175.0, 62.0, 0.22, 0.70, 0.18);
        }
        SoundPreset::CustomFile => return Vec::new(),
    }
    samples
}

fn get_preset_samples(preset: SoundPreset) -> Vec<f32> {
    let key = preset.label();
    let cache = SAMPLE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().unwrap();
    if let Some(existing) = guard.get(key) {
        return existing.clone();
    }
    let samples = generate_preset_samples(preset);
    guard.insert(key, samples.clone());
    samples
}

/// Scans common PoE 2 sound directories for `.mp3` / `.wav` files to offer in the UI picker.
pub fn discover_local_sounds() -> Vec<PathBuf> {
    let mut dirs_to_scan = Vec::new();
    if let Some(docs) = dirs::document_dir() {
        dirs_to_scan.push(docs.join("My Games").join("Path of Exile 2"));
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(home) = dirs::home_dir() {
            dirs_to_scan.push(
                home.join("Games/path-of-exile-2/drive_c/users/admin/Documents/My Games/Path of Exile 2"),
            );
        }
        dirs_to_scan.push(PathBuf::from("/usr/share/sounds/ocean/stereo"));
        dirs_to_scan.push(PathBuf::from("/usr/share/sounds/freedesktop/stereo"));
    }

    let mut out = Vec::new();
    for dir in dirs_to_scan {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                    let lower = ext.to_ascii_lowercase();
                    if matches!(lower.as_str(), "mp3" | "wav" | "ogg" | "oga") {
                        out.push(p);
                    }
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

pub fn play_sound_async(preset: SoundPreset, custom_path: &str, volume: f32) {
    let vol = volume.clamp(0.0, 1.5);
    if preset == SoundPreset::None || vol <= 0.005 {
        return;
    }
    let custom_owned = custom_path.trim().to_string();
    std::thread::spawn(move || {
        if preset == SoundPreset::CustomFile {
            if !custom_owned.is_empty() && Path::new(&custom_owned).exists() {
                play_file_platform(&custom_owned, vol);
            }
            return;
        }
        let samples = get_preset_samples(preset);
        if !samples.is_empty() {
            play_wav_bytes_platform(preset, &samples, vol);
        }
    });
}

#[cfg(target_os = "linux")]
fn play_wav_bytes_platform(preset: SoundPreset, samples: &[f32], volume: f32) {
    let slug: String = preset
        .label()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let tmp = PathBuf::from(format!("/tmp/poe2-helper-snd-{slug}.wav"));
    if !tmp.exists() {
        let wav = build_wav(samples, 1.0);
        let _ = std::fs::write(&tmp, wav);
    }
    if let Some(p) = tmp.to_str() {
        play_file_platform(p, volume);
    }
}

#[cfg(target_os = "linux")]
fn play_file_platform(path: &str, volume: f32) {
    use std::process::{Command, Stdio};
    let vol = volume.clamp(0.0, 1.5);
    let is_wav = path.to_ascii_lowercase().ends_with(".wav");
    if is_wav {
        let pw_vol = format!("{vol:.2}");
        if Command::new("pw-play")
            .args(["--volume", &pw_vol, path])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return;
        }
        let pa_vol = ((vol * 65536.0).round() as u32).to_string();
        if Command::new("paplay")
            .args(["--volume", &pa_vol, path])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return;
        }
    }
    let ff_vol = ((vol * 100.0).clamp(0.0, 100.0).round() as u32).to_string();
    if Command::new("ffplay")
        .args(["-nodisp", "-autoexit", "-loglevel", "quiet", "-volume", &ff_vol, path])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
    {
        return;
    }
    let mpv_vol = format!("--volume={}", (vol * 100.0).clamp(0.0, 130.0).round() as u32);
    if !Command::new("mpv")
        .args(["--no-video", "--really-quiet", &mpv_vol, path])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
    {
        eprintln!("poe2-helper audio warning: failed to play {path} via pw-play/paplay/ffplay/mpv");
    }
}

#[cfg(target_os = "windows")]
fn play_wav_bytes_platform(_preset: SoundPreset, samples: &[f32], volume: f32) {
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY};
    let wav = build_wav(samples, volume);
    unsafe {
        PlaySoundW(
            wav.as_ptr() as *const u16,
            std::ptr::null_mut(),
            SND_MEMORY | SND_ASYNC,
        );
        // Keep buffer alive long enough for SND_ASYNC playback
        std::thread::sleep(std::time::Duration::from_millis(650));
    }
}

#[cfg(target_os = "windows")]
#[link(name = "winmm")]
extern "system" {
    fn mciSendStringW(
        lpszCommand: *const u16,
        lpszReturnString: *mut u16,
        cchReturn: u32,
        hwndCallback: *mut std::ffi::c_void,
    ) -> u32;
}

#[cfg(target_os = "windows")]
fn play_file_platform(path: &str, volume: f32) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static MCI_SEQ: AtomicU32 = AtomicU32::new(1);

    let id = MCI_SEQ.fetch_add(1, Ordering::Relaxed);
    let alias = format!("poe2snd{id}");
    let vol_1000 = (volume.clamp(0.0, 1.0) * 1000.0).round() as u32;
    let open_cmd = format!("open \"{path}\" type mpegvideo alias {alias}\0");
    let vol_cmd = format!("setaudio {alias} volume to {vol_1000}\0");
    let play_cmd = format!("play {alias} wait\0");
    let close_cmd = format!("close {alias}\0");
    let open_w: Vec<u16> = open_cmd.encode_utf16().collect();
    let vol_w: Vec<u16> = vol_cmd.encode_utf16().collect();
    let play_w: Vec<u16> = play_cmd.encode_utf16().collect();
    let close_w: Vec<u16> = close_cmd.encode_utf16().collect();
    unsafe {
        if mciSendStringW(open_w.as_ptr(), std::ptr::null_mut(), 0, std::ptr::null_mut()) == 0 {
            mciSendStringW(vol_w.as_ptr(), std::ptr::null_mut(), 0, std::ptr::null_mut());
            mciSendStringW(play_w.as_ptr(), std::ptr::null_mut(), 0, std::ptr::null_mut());
            mciSendStringW(close_w.as_ptr(), std::ptr::null_mut(), 0, std::ptr::null_mut());
        }
    }
}
