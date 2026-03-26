use crate::commands::spotify::{SpotifyPlaylistResult, SpotifyTrack};
use regex::Regex;

pub async fn fetch_playlist(url: &str) -> Result<SpotifyPlaylistResult, String> {
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36")
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let resp = client.get(url)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch page: {}", e))?;

    let html = resp.text().await
        .map_err(|e| format!("Failed to read response: {}", e))?;

    // Extract playlist ID from URL
    let playlist_id = extract_playlist_id(url);

    // Try initialState base64 approach
    if let Some(result) = parse_initial_state(&html, playlist_id.as_deref()) {
        if !result.tracks.is_empty() {
            return Ok(result);
        }
    }

    // Fallback: JSON-LD / meta tags
    if let Some(result) = parse_meta_tags(&html) {
        if !result.tracks.is_empty() {
            return Ok(result);
        }
    }

    Err("No tracks found in playlist".into())
}

fn extract_playlist_id(url: &str) -> Option<String> {
    let re = Regex::new(r"playlist/([a-zA-Z0-9]+)").ok()?;
    re.captures(url).map(|c| c[1].to_string())
}

fn parse_initial_state(html: &str, playlist_id: Option<&str>) -> Option<SpotifyPlaylistResult> {
    // Find base64-encoded initialState in script tags
    let re = Regex::new(r#"<script[^>]*id="initialState"[^>]*>([^<]+)</script>"#).ok()?;
    let b64 = re.captures(html)?.get(1)?.as_str().trim();

    let decoded = base64::Engine::decode(
        &base64::engine::general_purpose::STANDARD,
        b64,
    ).ok()?;
    let json_str = String::from_utf8(decoded).ok()?;
    let root: serde_json::Value = serde_json::from_str(&json_str).ok()?;

    // Navigate to entities.items
    let items = root.pointer("/entities/items")?.as_object()?;

    // Find playlist entity by key pattern
    let mut playlist_entity: Option<&serde_json::Value> = None;

    if let Some(pid) = playlist_id {
        let key = format!("spotify:playlist:{}", pid);
        playlist_entity = items.get(&key);
    }

    if playlist_entity.is_none() {
        for (key, value) in items {
            if key.starts_with("spotify:playlist:") {
                playlist_entity = Some(value);
                break;
            }
        }
    }

    let entity = playlist_entity?;
    let name = entity.pointer("/name")
        .or_else(|| entity.pointer("/attributes/name"))
        .and_then(|v| v.as_str())
        .unwrap_or("Playlist")
        .to_string();

    // Extract track list from content.items or trackList
    let track_items = entity.pointer("/content/items")
        .or_else(|| entity.pointer("/trackList"))
        .and_then(|v| v.as_array())?;

    let mut tracks = Vec::new();

    for item in track_items {
        // Try multiple data paths: itemV2.data, item.data, track, data
        let track_data = item.pointer("/itemV2/data")
            .or_else(|| item.pointer("/item/data"))
            .or_else(|| item.get("track"))
            .or_else(|| item.get("data"))
            .unwrap_or(item);

        let title = match track_data.pointer("/name").and_then(|v| v.as_str()) {
            Some(t) => t,
            None => continue,
        };

        // Artist fallbacks
        let artist = extract_artist(track_data);

        // Duration fallbacks
        let duration_ms = track_data.pointer("/duration/totalMilliseconds")
            .and_then(|v| v.as_u64())
            .or_else(|| track_data.get("duration_ms").and_then(|v| v.as_u64()))
            .or_else(|| track_data.get("durationMs").and_then(|v| v.as_u64()))
            .unwrap_or(0);

        // Artwork fallbacks
        let artwork_url = extract_artwork(track_data);

        tracks.push(SpotifyTrack {
            title: title.to_string(),
            artist,
            duration_ms,
            artwork_url,
        });
    }

    Some(SpotifyPlaylistResult { name, tracks })
}

fn extract_artist(data: &serde_json::Value) -> String {
    // Try artists.items[].profile.name
    if let Some(artists) = data.pointer("/artists/items").and_then(|v| v.as_array()) {
        let names: Vec<&str> = artists.iter()
            .filter_map(|a| a.pointer("/profile/name").and_then(|v| v.as_str()))
            .collect();
        if !names.is_empty() {
            return names.join(", ");
        }
    }

    // Try artists[].name
    if let Some(artists) = data.get("artists").and_then(|v| v.as_array()) {
        let names: Vec<&str> = artists.iter()
            .filter_map(|a| a.get("name").and_then(|v| v.as_str()))
            .collect();
        if !names.is_empty() {
            return names.join(", ");
        }
    }

    "Unknown Artist".to_string()
}

fn extract_artwork(data: &serde_json::Value) -> Option<String> {
    // Try albumOfTrack.coverArt.sources[]
    if let Some(sources) = data.pointer("/albumOfTrack/coverArt/sources").and_then(|v| v.as_array()) {
        if let Some(src) = sources.first() {
            if let Some(url) = src.get("url").and_then(|v| v.as_str()) {
                return Some(url.to_string());
            }
        }
    }

    // Try album.images[]
    if let Some(images) = data.pointer("/album/images").and_then(|v| v.as_array()) {
        if let Some(img) = images.first() {
            if let Some(url) = img.get("url").and_then(|v| v.as_str()) {
                return Some(url.to_string());
            }
        }
    }

    None
}

fn parse_meta_tags(html: &str) -> Option<SpotifyPlaylistResult> {
    // Try to find JSON-LD script
    let re = Regex::new(r#"<script type="application/ld\+json">([^<]+)</script>"#).ok()?;
    let json_str = re.captures(html)?.get(1)?.as_str();
    let data: serde_json::Value = serde_json::from_str(json_str).ok()?;

    let name = data.get("name").and_then(|v| v.as_str()).unwrap_or("Playlist").to_string();
    let track_items = data.pointer("/track").and_then(|v| v.as_array())?;

    let tracks: Vec<SpotifyTrack> = track_items.iter().filter_map(|t| {
        let title = t.get("name").and_then(|v| v.as_str())?.to_string();
        let artist = t.pointer("/byArtist/name")
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown Artist")
            .to_string();
        Some(SpotifyTrack {
            title,
            artist,
            duration_ms: 0,
            artwork_url: None,
        })
    }).collect();

    Some(SpotifyPlaylistResult { name, tracks })
}

