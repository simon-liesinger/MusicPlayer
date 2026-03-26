use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub available: bool,
    pub version: String,
    pub download_url: String,
    pub notes: String,
}

#[tauri::command]
pub async fn check_update() -> Result<UpdateInfo, String> {
    let current_version = env!("CARGO_PKG_VERSION");

    let client = reqwest::Client::new();
    let resp = client
        .get("https://api.github.com/repos/simon-liesinger/MusicPlayer/releases/latest")
        .header("User-Agent", "MusicPlayer")
        .send()
        .await
        .map_err(|e| format!("Failed to check for updates: {}", e))?;

    if !resp.status().is_success() {
        return Ok(UpdateInfo {
            available: false,
            version: current_version.to_string(),
            download_url: String::new(),
            notes: String::new(),
        });
    }

    let json: serde_json::Value = resp.json().await
        .map_err(|e| format!("Failed to parse response: {}", e))?;

    let latest = json["tag_name"].as_str().unwrap_or("v0.0.0")
        .trim_start_matches('v');
    let available = latest != current_version && latest > current_version;

    let download_url = json["assets"]
        .as_array()
        .and_then(|assets| {
            let os = std::env::consts::OS;
            assets.iter().find(|a| {
                let name = a["name"].as_str().unwrap_or("");
                match os {
                    "macos" => name.ends_with(".dmg"),
                    "windows" => name.ends_with(".msi") || name.ends_with(".exe"),
                    "linux" => name.ends_with(".AppImage") || name.ends_with(".deb"),
                    _ => false,
                }
            })
        })
        .and_then(|a| a["browser_download_url"].as_str())
        .unwrap_or("")
        .to_string();

    Ok(UpdateInfo {
        available,
        version: latest.to_string(),
        download_url,
        notes: json["body"].as_str().unwrap_or("").to_string(),
    })
}
