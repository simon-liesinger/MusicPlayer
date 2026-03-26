mod commands;
mod store;
mod spotify_scraper;
mod spotify_api;

use std::sync::Mutex;
use store::Store;

pub struct AppStore(pub Mutex<Store>);

pub fn run() {
    let store = Store::new();

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppStore(Mutex::new(store)))
        .invoke_handler(tauri::generate_handler![
            commands::playlist::load_playlists,
            commands::playlist::create_playlist,
            commands::playlist::rename_playlist,
            commands::playlist::delete_playlist,
            commands::playlist::add_song,
            commands::playlist::remove_songs,
            commands::playlist::copy_songs,
            commands::playlist::get_song_path,
            commands::playlist::update_song_loudness,
            commands::playlist::get_music_dir,
            commands::download::find_ytdlp,
            commands::download::search_track,
            commands::download::download_track,
            commands::spotify::fetch_spotify_playlist,
            commands::spotify::configure_spotify_api,
            commands::spotify::is_spotify_configured,
            commands::spotify::clear_spotify_credentials,
            commands::audio::analyze_loudness,
            commands::audio::analyze_bpm,
            commands::audio::update_song_bpm,
            commands::updater::check_update,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
