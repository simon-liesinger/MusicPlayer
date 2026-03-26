use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub file_path: String,
    #[serde(default)]
    pub duration: f64,
    pub artwork_url: Option<String>,
    #[serde(default)]
    pub order_index: i32,
    pub loudness_db: Option<f32>,
    pub bpm: Option<f32>,
    pub bpm_confidence: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub spotify_url: Option<String>,
    pub created_at: String,
    #[serde(default)]
    pub songs: Vec<Song>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub spotify_client_id: String,
    pub spotify_client_secret: String,
    pub ytdlp_path: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            spotify_client_id: String::new(),
            spotify_client_secret: String::new(),
            ytdlp_path: String::new(),
        }
    }
}

pub struct Store {
    pub playlists: Vec<Playlist>,
    pub settings: Settings,
    data_dir: PathBuf,
    music_dir: PathBuf,
}

impl Store {
    pub fn new() -> Self {
        let data_dir = dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("com.musicplayer.app");
        fs::create_dir_all(&data_dir).ok();

        let music_dir = dirs::audio_dir()
            .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join("Music"))
            .join("MusicPlayer");
        fs::create_dir_all(&music_dir).ok();

        let mut store = Self {
            playlists: Vec::new(),
            settings: Settings::default(),
            data_dir,
            music_dir,
        };
        store.load();
        store
    }

    fn playlists_path(&self) -> PathBuf {
        self.data_dir.join("playlists.json")
    }

    fn settings_path(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }

    pub fn music_dir(&self) -> &PathBuf {
        &self.music_dir
    }

    pub fn playlist_music_dir(&self, playlist: &Playlist) -> PathBuf {
        let safe_name = playlist.name.replace('/', "-").replace(':', "-");
        let dir = self.music_dir.join(&safe_name);
        fs::create_dir_all(&dir).ok();
        dir
    }

    fn load(&mut self) {
        // Load playlists
        if let Ok(data) = fs::read_to_string(self.playlists_path()) {
            if let Ok(playlists) = serde_json::from_str(&data) {
                self.playlists = playlists;
            }
        }
        // Load settings
        if let Ok(data) = fs::read_to_string(self.settings_path()) {
            if let Ok(settings) = serde_json::from_str(&data) {
                self.settings = settings;
            }
        }
    }

    pub fn save_playlists(&self) {
        if let Ok(json) = serde_json::to_string_pretty(&self.playlists) {
            fs::write(self.playlists_path(), json).ok();
        }
    }

    pub fn save_settings(&self) {
        if let Ok(json) = serde_json::to_string_pretty(&self.settings) {
            fs::write(self.settings_path(), json).ok();
        }
    }
}
