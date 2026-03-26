use crate::commands::spotify::{SpotifyPlaylistResult, SpotifyTrack};
use regex::Regex;

pub async fn fetch_playlist(
    url: &str,
    client_id: &str,
    client_secret: &str,
) -> Result<SpotifyPlaylistResult, String> {
    let playlist_id = extract_playlist_id(url)
        .ok_or("Invalid Spotify playlist URL")?;

    // Get access token via Client Credentials
    let client = reqwest::Client::new();
    let token_resp = client
        .post("https://accounts.spotify.com/api/token")
        .form(&[("grant_type", "client_credentials")])
        .basic_auth(client_id, Some(client_secret))
        .send()
        .await
        .map_err(|e| format!("Token request failed: {}", e))?;

    let token_json: serde_json::Value = token_resp.json().await
        .map_err(|e| format!("Failed to parse token response: {}", e))?;

    let access_token = token_json["access_token"].as_str()
        .ok_or("No access token in response")?;

    // Fetch playlist
    let playlist_resp = client
        .get(&format!("https://api.spotify.com/v1/playlists/{}", playlist_id))
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|e| format!("Playlist request failed: {}", e))?;

    let playlist_json: serde_json::Value = playlist_resp.json().await
        .map_err(|e| format!("Failed to parse playlist: {}", e))?;

    let name = playlist_json["name"].as_str().unwrap_or("Playlist").to_string();

    let mut tracks = Vec::new();
    let mut next_url: Option<String> = None;

    // Parse first page
    if let Some(items) = playlist_json.pointer("/tracks/items").and_then(|v| v.as_array()) {
        parse_track_items(items, &mut tracks);
        next_url = playlist_json.pointer("/tracks/next")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }

    // Paginate
    while let Some(url) = next_url.take() {
        let page_resp = client
            .get(&url)
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(|e| format!("Pagination failed: {}", e))?;

        let page_json: serde_json::Value = page_resp.json().await
            .map_err(|e| format!("Failed to parse page: {}", e))?;

        if let Some(items) = page_json.get("items").and_then(|v| v.as_array()) {
            parse_track_items(items, &mut tracks);
        }

        next_url = page_json.get("next")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
    }

    Ok(SpotifyPlaylistResult { name, tracks })
}

fn parse_track_items(items: &[serde_json::Value], tracks: &mut Vec<SpotifyTrack>) {
    for item in items {
        let track = match item.get("track") {
            Some(t) if !t.is_null() => t,
            _ => continue,
        };

        let title = match track.get("name").and_then(|v| v.as_str()) {
            Some(t) => t.to_string(),
            None => continue,
        };

        let artist = track.get("artists")
            .and_then(|v| v.as_array())
            .map(|artists| {
                artists.iter()
                    .filter_map(|a| a.get("name").and_then(|v| v.as_str()))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_else(|| "Unknown Artist".to_string());

        let duration_ms = track.get("duration_ms")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        let artwork_url = track.pointer("/album/images/0/url")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        tracks.push(SpotifyTrack {
            title,
            artist,
            duration_ms,
            artwork_url,
        });
    }
}

fn extract_playlist_id(url: &str) -> Option<String> {
    let re = Regex::new(r"playlist/([a-zA-Z0-9]+)").ok()?;
    re.captures(url).map(|c| c[1].to_string())
}
