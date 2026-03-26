use crate::AppStore;
use crate::store::{Playlist, Song};
use tauri::State;
use uuid::Uuid;
use chrono::Utc;
use std::fs;

#[tauri::command]
pub fn load_playlists(store: State<AppStore>) -> Vec<Playlist> {
    let store = store.0.lock().unwrap();
    store.playlists.clone()
}

#[tauri::command]
pub fn create_playlist(name: String, store: State<AppStore>) -> Playlist {
    let mut store = store.0.lock().unwrap();
    let playlist = Playlist {
        id: Uuid::new_v4().to_string(),
        name,
        spotify_url: None,
        created_at: Utc::now().to_rfc3339(),
        songs: Vec::new(),
    };
    store.playlists.push(playlist.clone());
    store.save_playlists();
    playlist
}

#[tauri::command]
pub fn rename_playlist(id: String, name: String, store: State<AppStore>) -> Result<(), String> {
    let mut store = store.0.lock().unwrap();
    if let Some(p) = store.playlists.iter_mut().find(|p| p.id == id) {
        p.name = name;
        store.save_playlists();
        Ok(())
    } else {
        Err("Playlist not found".into())
    }
}

#[tauri::command]
pub fn delete_playlist(id: String, store: State<AppStore>) -> Result<(), String> {
    let mut store = store.0.lock().unwrap();
    if let Some(idx) = store.playlists.iter().position(|p| p.id == id) {
        let playlist = &store.playlists[idx];
        // Delete music directory for this playlist
        let music_dir = store.playlist_music_dir(playlist);
        let _ = fs::remove_dir_all(&music_dir);
        store.playlists.remove(idx);
        store.save_playlists();
        Ok(())
    } else {
        Err("Playlist not found".into())
    }
}

#[tauri::command]
pub fn add_song(
    playlist_id: String,
    title: String,
    artist: String,
    file_path: String,
    duration: f64,
    artwork_url: Option<String>,
    store: State<AppStore>,
) -> Result<Song, String> {
    let mut store = store.0.lock().unwrap();
    if let Some(p) = store.playlists.iter_mut().find(|p| p.id == playlist_id) {
        let order_index = p.songs.len() as i32;
        let song = Song {
            id: Uuid::new_v4().to_string(),
            title,
            artist,
            file_path,
            duration,
            artwork_url,
            order_index,
            loudness_db: None,
            bpm: None,
            bpm_confidence: None,
        };
        p.songs.push(song.clone());
        store.save_playlists();
        Ok(song)
    } else {
        Err("Playlist not found".into())
    }
}

#[tauri::command]
pub fn remove_songs(
    playlist_id: String,
    song_ids: Vec<String>,
    store: State<AppStore>,
) -> Result<(), String> {
    let mut store = store.0.lock().unwrap();
    if let Some(p) = store.playlists.iter_mut().find(|p| p.id == playlist_id) {
        for song_id in &song_ids {
            if let Some(song) = p.songs.iter().find(|s| s.id == *song_id) {
                let _ = fs::remove_file(&song.file_path);
            }
        }
        p.songs.retain(|s| !song_ids.contains(&s.id));
        // Re-index
        for (i, song) in p.songs.iter_mut().enumerate() {
            song.order_index = i as i32;
        }
        store.save_playlists();
        Ok(())
    } else {
        Err("Playlist not found".into())
    }
}

#[tauri::command]
pub fn copy_songs(
    from_playlist_id: String,
    to_playlist_id: String,
    song_ids: Vec<String>,
    store: State<AppStore>,
) -> Result<(), String> {
    let mut store = store.0.lock().unwrap();

    // Collect songs to copy
    let from_playlist = store.playlists.iter()
        .find(|p| p.id == from_playlist_id)
        .ok_or("Source playlist not found")?;
    let to_playlist = store.playlists.iter()
        .find(|p| p.id == to_playlist_id)
        .ok_or("Target playlist not found")?;
    let dest_dir = store.playlist_music_dir(to_playlist);

    let songs_to_copy: Vec<Song> = from_playlist.songs.iter()
        .filter(|s| song_ids.contains(&s.id))
        .cloned()
        .collect();

    let to_playlist = store.playlists.iter_mut()
        .find(|p| p.id == to_playlist_id)
        .unwrap();

    for song in songs_to_copy {
        let src = std::path::Path::new(&song.file_path);
        if let Some(filename) = src.file_name() {
            let dest = dest_dir.join(filename);
            if fs::copy(src, &dest).is_ok() {
                let order_index = to_playlist.songs.len() as i32;
                to_playlist.songs.push(Song {
                    id: Uuid::new_v4().to_string(),
                    file_path: dest.to_string_lossy().to_string(),
                    order_index,
                    ..song
                });
            }
        }
    }

    store.save_playlists();
    Ok(())
}

#[tauri::command]
pub fn get_song_path(
    playlist_id: String,
    song_id: String,
    store: State<AppStore>,
) -> Result<String, String> {
    let store = store.0.lock().unwrap();
    if let Some(p) = store.playlists.iter().find(|p| p.id == playlist_id) {
        if let Some(s) = p.songs.iter().find(|s| s.id == song_id) {
            return Ok(s.file_path.clone());
        }
    }
    Err("Song not found".into())
}

#[tauri::command]
pub fn update_song_loudness(
    playlist_id: String,
    song_id: String,
    loudness_db: f32,
    store: State<AppStore>,
) -> Result<(), String> {
    let mut store = store.0.lock().unwrap();
    if let Some(p) = store.playlists.iter_mut().find(|p| p.id == playlist_id) {
        if let Some(s) = p.songs.iter_mut().find(|s| s.id == song_id) {
            s.loudness_db = Some(loudness_db);
            store.save_playlists();
            return Ok(());
        }
    }
    Err("Song not found".into())
}

#[tauri::command]
pub fn get_music_dir(store: State<AppStore>) -> String {
    let store = store.0.lock().unwrap();
    store.music_dir().to_string_lossy().to_string()
}
