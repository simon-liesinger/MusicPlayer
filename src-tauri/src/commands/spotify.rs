use crate::AppStore;
use crate::spotify_scraper;
use crate::spotify_api;
use serde::Serialize;
use tauri::State;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyTrack {
    pub title: String,
    pub artist: String,
    pub duration_ms: u64,
    pub artwork_url: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyPlaylistResult {
    pub name: String,
    pub tracks: Vec<SpotifyTrack>,
}

#[tauri::command]
pub async fn fetch_spotify_playlist(
    url: String,
    store: State<'_, AppStore>,
) -> Result<SpotifyPlaylistResult, String> {
    // Try scraper first (no API key needed)
    match spotify_scraper::fetch_playlist(&url).await {
        Ok(result) if !result.tracks.is_empty() => return Ok(result),
        _ => {}
    }

    // Fallback to API if configured
    let (client_id, client_secret) = {
        let store = store.0.lock().unwrap();
        (
            store.settings.spotify_client_id.clone(),
            store.settings.spotify_client_secret.clone(),
        )
    };

    if !client_id.is_empty() && !client_secret.is_empty() {
        return spotify_api::fetch_playlist(&url, &client_id, &client_secret).await;
    }

    Err("Could not fetch playlist. Try configuring Spotify API credentials in Settings.".into())
}

#[tauri::command]
pub fn configure_spotify_api(
    client_id: String,
    client_secret: String,
    store: State<AppStore>,
) -> Result<(), String> {
    let mut store = store.0.lock().unwrap();
    store.settings.spotify_client_id = client_id;
    store.settings.spotify_client_secret = client_secret;
    store.save_settings();
    Ok(())
}

#[tauri::command]
pub fn is_spotify_configured(store: State<AppStore>) -> bool {
    let store = store.0.lock().unwrap();
    !store.settings.spotify_client_id.is_empty() && !store.settings.spotify_client_secret.is_empty()
}

#[tauri::command]
pub fn clear_spotify_credentials(store: State<AppStore>) -> Result<(), String> {
    let mut store = store.0.lock().unwrap();
    store.settings.spotify_client_id.clear();
    store.settings.spotify_client_secret.clear();
    store.save_settings();
    Ok(())
}
