use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use serde::Serialize;
use std::fs::File;
use std::process::Command;
use crate::AppStore;
use tauri::State;

const AUBIO_CANDIDATES: &[&str] = &[
    "/opt/homebrew/bin/aubio",
    "/usr/local/bin/aubio",
    "/usr/bin/aubio",
];

fn find_aubio() -> Option<String> {
    for candidate in AUBIO_CANDIDATES {
        if std::path::Path::new(candidate).exists() {
            return Some(candidate.to_string());
        }
    }
    if let Some(home) = dirs::home_dir() {
        let local = home.join(".local/bin/aubio");
        if local.exists() {
            return Some(local.to_string_lossy().to_string());
        }
    }
    None
}

fn aubio_detect_bpm(file_path: &str) -> Option<f32> {
    let aubio = find_aubio()?;
    eprintln!("[BPM] Found aubio at: {}", aubio);
    let output = Command::new(&aubio)
        .args(["tempo", file_path])
        .output()
        .ok()?;

    eprintln!("[BPM] aubio exit status: {}", output.status);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    eprintln!("[BPM] aubio stdout: {:?}", stdout.as_ref());
    if !stderr.is_empty() {
        eprintln!("[BPM] aubio stderr: {:?}", stderr.as_ref());
    }

    if !output.status.success() {
        return None;
    }

    // Output may have beat timestamps then "100.04 bpm" on the last line
    for line in stdout.lines().rev() {
        if let Some(bpm_str) = line.trim().strip_suffix("bpm") {
            if let Ok(bpm) = bpm_str.trim().parse::<f32>() {
                if bpm > 0.0 {
                    eprintln!("[BPM] aubio detected: {} bpm", bpm);
                    return Some(bpm);
                }
            }
        }
    }
    eprintln!("[BPM] aubio: could not parse BPM from output");
    None
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BpmResult {
    pub bpm: f32,
    pub confidence: f32,
}

fn decode_to_mono(file_path: &str) -> Result<(Vec<f32>, u32), String> {
    let file = File::open(file_path)
        .map_err(|e| format!("Failed to open file: {}", e))?;

    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if file_path.ends_with(".mp3") {
        hint.with_extension("mp3");
    } else if file_path.ends_with(".wav") {
        hint.with_extension("wav");
    } else if file_path.ends_with(".flac") {
        hint.with_extension("flac");
    }

    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| format!("Failed to probe audio: {}", e))?;

    let mut format_reader = probed.format;
    let track = format_reader.default_track()
        .ok_or("No audio track found")?;
    let track_id = track.id;
    let sample_rate = track.codec_params.sample_rate.unwrap_or(44100);
    let channels = track.codec_params.channels
        .map(|c| c.count())
        .unwrap_or(2) as usize;

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("Failed to create decoder: {}", e))?;

    let mut samples = Vec::new();

    loop {
        let packet = match format_reader.next_packet() {
            Ok(packet) => packet,
            Err(_) => break,
        };

        if packet.track_id() != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(_) => continue,
        };

        let spec = *decoded.spec();
        let num_samples = decoded.capacity();
        let mut sample_buf = SampleBuffer::<f32>::new(num_samples as u64, spec);
        sample_buf.copy_interleaved_ref(decoded);

        let interleaved = sample_buf.samples();
        // Downmix to mono
        if channels > 1 {
            for chunk in interleaved.chunks(channels) {
                let sum: f32 = chunk.iter().sum();
                samples.push(sum / channels as f32);
            }
        } else {
            samples.extend_from_slice(interleaved);
        }
    }

    Ok((samples, sample_rate))
}

#[tauri::command]
pub fn analyze_loudness(file_path: String) -> Result<f32, String> {
    let (samples, _) = decode_to_mono(&file_path)?;

    if samples.is_empty() {
        return Err("No audio samples found".into());
    }

    let sum_squares: f64 = samples.iter().map(|&s| (s as f64) * (s as f64)).sum();
    let rms = (sum_squares / samples.len() as f64).sqrt();
    let db = if rms > 0.0 {
        20.0 * (rms as f32).log10()
    } else {
        -60.0
    };

    Ok(db)
}

#[tauri::command]
pub fn analyze_bpm(file_path: String) -> Result<BpmResult, String> {
    // Try aubio first (much more accurate)
    if let Some(aubio_bpm) = aubio_detect_bpm(&file_path) {
        // Decode audio and compute confidence via autocorrelation
        let confidence = match decode_to_mono(&file_path) {
            Ok((samples, sample_rate)) if samples.len() >= sample_rate as usize * 4 => {
                compute_confidence(&samples, sample_rate, aubio_bpm)
            }
            _ => 0.5, // Default confidence if we can't compute it
        };
        return Ok(BpmResult {
            bpm: (aubio_bpm * 10.0).round() / 10.0,
            confidence: (confidence * 100.0).round() / 100.0,
        });
    }

    // Fallback to custom algorithm if aubio is not installed
    let (samples, sample_rate) = decode_to_mono(&file_path)?;

    if samples.len() < sample_rate as usize * 4 {
        return Err("Audio too short for BPM analysis".into());
    }

    detect_bpm(&samples, sample_rate)
}

/// Compute confidence for a given BPM using autocorrelation.
/// Returns 0.0-1.0 indicating how strong the beat is at the given BPM.
fn compute_confidence(samples: &[f32], sample_rate: u32, target_bpm: f32) -> f32 {
    let decimate = (sample_rate / 4000).max(1) as usize;
    let ds: Vec<f32> = samples.iter().step_by(decimate).copied().collect();
    let sr = sample_rate as f32 / decimate as f32;

    let hop = ((sr * 0.01) as usize).max(1);
    let win = ((sr * 0.03) as usize).max(2);

    let mut energies: Vec<f32> = Vec::new();
    let mut pos = 0;
    while pos + win <= ds.len() {
        let e: f32 = ds[pos..pos + win].iter().map(|&s| s * s).sum();
        energies.push(e);
        pos += hop;
    }

    if energies.len() < 200 {
        return 0.0;
    }

    // Log-energy onset detection
    let mut onsets = vec![0.0f32; energies.len()];
    for i in 1..energies.len() {
        let diff = (energies[i] + 1e-10).ln() - (energies[i - 1] + 1e-10).ln();
        onsets[i] = diff.max(0.0);
    }

    // Normalize
    let max_val = onsets.iter().cloned().fold(0.0f32, f32::max);
    if max_val > 0.0 {
        for v in onsets.iter_mut() { *v /= max_val; }
    }

    let onset_rate = 1.0 / 0.01;
    let target_lag = (onset_rate * 60.0 / target_bpm) as usize;
    if target_lag == 0 || target_lag >= onsets.len() / 2 {
        return 0.0;
    }

    // Autocorrelation at target lag
    let n = onsets.len() - target_lag;
    let mut target_corr: f32 = 0.0;
    for i in 0..n {
        target_corr += onsets[i] * onsets[i + target_lag];
    }
    target_corr /= n as f32;

    // Mean autocorrelation over full BPM range for comparison
    let min_lag = (onset_rate * 60.0 / 240.0) as usize;
    let max_lag = ((onset_rate * 60.0 / 40.0) as usize).min(onsets.len() / 2);
    let step = ((max_lag - min_lag) / 50).max(1);

    let mut sum_corr = 0.0f32;
    let mut count = 0;
    let mut lag = min_lag;
    while lag <= max_lag {
        let n2 = onsets.len() - lag;
        let mut c: f32 = 0.0;
        for i in 0..n2 {
            c += onsets[i] * onsets[i + lag];
        }
        c /= n2 as f32;
        sum_corr += c;
        count += 1;
        lag += step;
    }

    let mean_corr = if count > 0 { sum_corr / count as f32 } else { 0.0 };
    if mean_corr <= 0.0 {
        return 0.0;
    }

    ((target_corr / mean_corr - 1.0).max(0.0) / 5.0).min(1.0)
}

/// BPM detection via multi-band onset detection + autocorrelation
/// with tempo weighting and octave correction.
fn detect_bpm(samples: &[f32], sample_rate: u32) -> Result<BpmResult, String> {
    // Step 0: Downsample to ~4kHz to focus on bass/low-mid frequencies
    let decimate = (sample_rate / 4000).max(1) as usize;
    let ds: Vec<f32> = samples.iter().step_by(decimate).copied().collect();
    let sr = sample_rate as f32 / decimate as f32;

    // Apply simple low-pass filter (moving average) to further focus on bass
    let filter_len = (sr / 200.0) as usize; // ~200Hz cutoff
    let filter_len = filter_len.max(2);
    let mut filtered = vec![0.0f32; ds.len()];
    let mut running_sum = 0.0f32;
    for i in 0..ds.len() {
        running_sum += ds[i];
        if i >= filter_len {
            running_sum -= ds[i - filter_len];
        }
        let count = (i + 1).min(filter_len) as f32;
        filtered[i] = running_sum / count;
    }

    // Step 1: Compute energy in overlapping windows (10ms hops, 30ms windows)
    let hop = (sr * 0.01) as usize; // 10ms
    let win = (sr * 0.03) as usize; // 30ms
    let hop = hop.max(1);
    let win = win.max(2);

    let mut energies: Vec<f32> = Vec::new();
    let mut pos = 0;
    while pos + win <= filtered.len() {
        let e: f32 = filtered[pos..pos + win].iter().map(|&s| s * s).sum();
        energies.push(e);
        pos += hop;
    }

    if energies.len() < 200 {
        return Err("Audio too short".into());
    }

    // Step 2: Log-energy onset detection with adaptive threshold
    let mut onsets = vec![0.0f32; energies.len()];
    for i in 1..energies.len() {
        let log_e = (energies[i] + 1e-10).ln();
        let log_prev = (energies[i - 1] + 1e-10).ln();
        let diff = log_e - log_prev;
        onsets[i] = if diff > 0.0 { diff } else { 0.0 };
    }

    // Subtract local mean to reduce noise (adaptive threshold)
    let mean_radius = 15;
    let mut thresholded = vec![0.0f32; onsets.len()];
    for i in 0..onsets.len() {
        let start = i.saturating_sub(mean_radius);
        let end = (i + mean_radius + 1).min(onsets.len());
        let mean: f32 = onsets[start..end].iter().sum::<f32>() / (end - start) as f32;
        thresholded[i] = (onsets[i] - mean * 1.5).max(0.0);
    }

    // Normalize
    let max_val = thresholded.iter().cloned().fold(0.0f32, f32::max);
    if max_val > 0.0 {
        for v in thresholded.iter_mut() {
            *v /= max_val;
        }
    }

    // Step 3: Autocorrelation over BPM range [40, 240]
    let onset_rate = 1.0 / 0.01; // 100 onsets/sec (10ms hop)
    let min_lag = (onset_rate * 60.0 / 240.0) as usize; // lag for 240 BPM
    let max_lag = (onset_rate * 60.0 / 40.0) as usize;  // lag for 40 BPM
    let max_lag = max_lag.min(thresholded.len() / 2);

    if min_lag >= max_lag {
        return Err("Cannot determine BPM range".into());
    }

    // Compute raw autocorrelation for each lag
    let mut lag_data: Vec<(usize, f32, f32)> = Vec::new(); // (lag, bpm, corr)
    for lag in min_lag..=max_lag {
        let n = thresholded.len() - lag;
        let mut corr: f32 = 0.0;
        for i in 0..n {
            corr += thresholded[i] * thresholded[i + lag];
        }
        corr /= n as f32;
        let bpm = onset_rate * 60.0 / lag as f32;
        lag_data.push((lag, bpm, corr));
    }

    // Step 4: Apply tempo weighting (Gaussian centered at 120 BPM)
    // This biases towards the most common musical tempo range
    let center = 120.0f32;
    let sigma = 50.0f32;

    let weighted: Vec<(f32, f32, f32)> = lag_data.iter().map(|&(_, bpm, corr)| {
        let d = bpm - center;
        let w = (-d * d / (2.0 * sigma * sigma)).exp();
        (bpm, corr, corr * w)
    }).collect();

    // Step 5: Find top candidates and apply octave correction
    // Sort by weighted correlation
    let mut candidates: Vec<(f32, f32, f32)> = weighted.clone();
    candidates.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));

    // Take top 5 candidates that aren't too close to each other
    let mut top: Vec<(f32, f32)> = Vec::new(); // (bpm, raw_corr)
    for &(bpm, raw, _) in &candidates {
        if top.iter().all(|&(b, _)| (b - bpm).abs() > 5.0) {
            top.push((bpm, raw));
            if top.len() >= 5 {
                break;
            }
        }
    }

    if top.is_empty() {
        return Err("Could not detect BPM".into());
    }

    // Among top candidates, check harmonic relationships
    // Prefer BPM in the range [75, 165] when there's a harmonic pair
    let mut best_bpm = top[0].0;
    let best_raw = top[0].1;

    for &(candidate_bpm, candidate_corr) in &top {
        // Check if this candidate is roughly 2x or 0.5x the current best
        let ratio = candidate_bpm / best_bpm;
        let is_double = (ratio - 2.0).abs() < 0.15;
        let is_half = (ratio - 0.5).abs() < 0.08;

        if is_double && candidate_bpm >= 75.0 && candidate_bpm <= 165.0 {
            // Prefer the double if it's in typical range and has reasonable correlation
            if candidate_corr >= best_raw * 0.5 {
                best_bpm = candidate_bpm;
            }
        } else if is_half && candidate_bpm >= 75.0 && candidate_bpm <= 165.0 {
            if candidate_corr >= best_raw * 0.5 {
                best_bpm = candidate_bpm;
            }
        }
    }

    // Final octave check: if best is below 75, try doubling
    if best_bpm < 75.0 {
        let double = best_bpm * 2.0;
        if double <= 200.0 {
            // Find correlation at double
            if let Some(&(_, _, corr)) = lag_data.iter()
                .min_by_key(|&&(_, bpm, _)| ((bpm - double).abs() * 100.0) as i32)
            {
                if corr >= best_raw * 0.4 {
                    best_bpm = double;
                }
            }
        }
    }

    // If best is above 165, try halving
    if best_bpm > 165.0 {
        let half = best_bpm / 2.0;
        if half >= 60.0 {
            if let Some(&(_, _, corr)) = lag_data.iter()
                .min_by_key(|&&(_, bpm, _)| ((bpm - half).abs() * 100.0) as i32)
            {
                if corr >= best_raw * 0.4 {
                    best_bpm = half;
                }
            }
        }
    }

    // Step 6: Compute confidence
    // Ratio of best correlation peak to mean correlation
    let mean_corr: f32 = lag_data.iter().map(|d| d.2).sum::<f32>() / lag_data.len() as f32;
    let confidence = if mean_corr > 0.0 {
        ((best_raw / mean_corr - 1.0).max(0.0) / 5.0).min(1.0)
    } else {
        0.0
    };

    if best_bpm < 40.0 || best_bpm > 240.0 {
        return Err("Could not detect BPM".into());
    }

    Ok(BpmResult {
        bpm: (best_bpm * 10.0).round() / 10.0,
        confidence: (confidence * 100.0).round() / 100.0,
    })
}

#[tauri::command]
pub fn update_song_bpm(
    playlist_id: String,
    song_id: String,
    bpm: f32,
    confidence: Option<f32>,
    store: State<AppStore>,
) -> Result<(), String> {
    let mut store = store.0.lock().unwrap();
    if let Some(p) = store.playlists.iter_mut().find(|p| p.id == playlist_id) {
        if let Some(s) = p.songs.iter_mut().find(|s| s.id == song_id) {
            s.bpm = Some(bpm);
            s.bpm_confidence = confidence;
            store.save_playlists();
            return Ok(());
        }
    }
    Err("Song not found".into())
}
