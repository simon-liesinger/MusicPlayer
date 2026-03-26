use crate::AppStore;
use serde::Serialize;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use tauri::{AppHandle, Emitter, State};
use tokio::process::Command;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub track_title: String,
    pub percent: f64,
    pub status: String,
}

// macOS GUI apps don't inherit shell PATH, so check absolute paths
const YTDLP_CANDIDATES: &[&str] = &[
    "/opt/homebrew/bin/yt-dlp",
    "/usr/local/bin/yt-dlp",
    "/usr/bin/yt-dlp",
    "/opt/local/bin/yt-dlp",
];

fn resolve_ytdlp(stored_path: &str) -> Result<String, String> {
    if !stored_path.is_empty() && std::path::Path::new(stored_path).exists() {
        return Ok(stored_path.to_string());
    }

    for candidate in YTDLP_CANDIDATES {
        if std::path::Path::new(candidate).exists() {
            return Ok(candidate.to_string());
        }
    }

    // Check ~/.local/bin
    if let Some(home) = dirs::home_dir() {
        let local = home.join(".local/bin/yt-dlp");
        if local.exists() {
            return Ok(local.to_string_lossy().to_string());
        }
    }

    Err("yt-dlp not found. Install with: brew install yt-dlp".into())
}

#[tauri::command]
pub fn find_ytdlp(store: State<AppStore>) -> Result<String, String> {
    let store = store.0.lock().unwrap();
    resolve_ytdlp(&store.settings.ytdlp_path)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub duration: f64,
    pub channel: String,
}

/// Returns the duration in seconds of an audio file, or None if it cannot be determined.
fn get_audio_duration(path: &str) -> Option<f64> {
    let file = std::fs::File::open(path).ok()?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = std::path::Path::new(path).extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .ok()?;
    let track = probed.format.default_track()?;
    let params = &track.codec_params;
    let n_frames = params.n_frames?;
    let tb = params.time_base?;
    Some(n_frames as f64 * tb.numer as f64 / tb.denom as f64)
}

#[tauri::command]
pub async fn search_track(query: String, source: Option<String>, store: State<'_, AppStore>) -> Result<Vec<SearchResult>, String> {
    let ytdlp = {
        let stored = store.0.lock().unwrap().settings.ytdlp_path.clone();
        resolve_ytdlp(&stored)?
    };

    let prefix = match source.as_deref() {
        Some("soundcloud") => "scsearch5",
        _ => "ytsearch5",
    };

    let output = Command::new(&ytdlp)
        .args([
            &format!("{}:{}", prefix, query),
            "--dump-json",
            "--no-download",
            "--flat-playlist",
        ])
        .output()
        .await
        .map_err(|e| format!("Failed to run yt-dlp at {}: {}", ytdlp, e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("yt-dlp search failed: {}", stderr));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut results = Vec::new();

    for line in stdout.lines() {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
            results.push(SearchResult {
                title: v["title"].as_str().unwrap_or("Unknown").to_string(),
                url: v["url"].as_str()
                    .or_else(|| v["webpage_url"].as_str())
                    .unwrap_or("").to_string(),
                duration: v["duration"].as_f64().unwrap_or(0.0),
                channel: v["channel"].as_str()
                    .or_else(|| v["uploader"].as_str())
                    .unwrap_or("Unknown").to_string(),
            });
        }
    }

    Ok(results)
}

#[tauri::command]
pub async fn download_track(
    url: String,
    output_dir: String,
    title: String,
    app: AppHandle,
    store: State<'_, AppStore>,
) -> Result<String, String> {
    let ytdlp = {
        let stored = store.0.lock().unwrap().settings.ytdlp_path.clone();
        resolve_ytdlp(&stored)?
    };

    // Ensure output directory exists
    std::fs::create_dir_all(&output_dir)
        .map_err(|e| format!("Failed to create output dir: {}", e))?;

    // Sanitize filename
    let safe_title: String = title.chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let output_template = format!("{}/{}.%(ext)s", output_dir, safe_title);

    let _ = app.emit("download-progress", DownloadProgress {
        track_title: title.clone(),
        percent: 0.0,
        status: "downloading".to_string(),
    });

    let output = Command::new(&ytdlp)
        .args([
            &url,
            "-x",
            "--audio-format", "mp3",
            "--audio-quality", "0",
            "-o", &output_template,
            "--no-playlist",
        ])
        .output()
        .await
        .map_err(|e| format!("Failed to run yt-dlp at {}: {}", ytdlp, e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let _ = app.emit("download-progress", DownloadProgress {
            track_title: title.clone(),
            percent: 0.0,
            status: "error".to_string(),
        });
        return Err(format!("Download failed: {}", stderr));
    }

    // Minimum duration to accept — anything shorter is likely a free-sample preview (~30 s)
    const MIN_DURATION_SECS: f64 = 31.0;

    // Check duration and emit error + delete file if it is a sample preview.
    let check_duration = |path: &str| -> Result<(), String> {
        if let Some(dur) = get_audio_duration(path) {
            if dur < MIN_DURATION_SECS {
                std::fs::remove_file(path).ok();
                return Err(format!(
                    "Downloaded file is only {:.1}s — likely a free sample preview",
                    dur
                ));
            }
        }
        Ok(())
    };

    // Find the downloaded file
    let mp3_path = format!("{}/{}.mp3", output_dir, safe_title);
    if std::path::Path::new(&mp3_path).exists() {
        check_duration(&mp3_path).map_err(|e| {
            let _ = app.emit("download-progress", DownloadProgress {
                track_title: title.clone(),
                percent: 0.0,
                status: "error".to_string(),
            });
            e
        })?;
        let _ = app.emit("download-progress", DownloadProgress {
            track_title: title,
            percent: 100.0,
            status: "complete".to_string(),
        });
        return Ok(mp3_path);
    }

    // Try to find any file matching the pattern
    if let Ok(entries) = std::fs::read_dir(&output_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(&safe_title) {
                let found = entry.path().to_string_lossy().to_string();
                check_duration(&found).map_err(|e| {
                    let _ = app.emit("download-progress", DownloadProgress {
                        track_title: title.clone(),
                        percent: 0.0,
                        status: "error".to_string(),
                    });
                    e
                })?;
                let _ = app.emit("download-progress", DownloadProgress {
                    track_title: title,
                    percent: 100.0,
                    status: "complete".to_string(),
                });
                return Ok(found);
            }
        }
    }

    Err("Download completed but file not found".into())
}
