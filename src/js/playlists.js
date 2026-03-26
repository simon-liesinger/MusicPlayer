// Playlist-specific JS (drag-drop, reorder, etc.)
// Currently handled in app.js, this file reserved for future enhancements

// File drop handler
document.addEventListener('dragover', (e) => {
    e.preventDefault();
});

document.addEventListener('drop', async (e) => {
    e.preventDefault();
    if (!state.currentPlaylist) return;

    const files = [...e.dataTransfer.files].filter(f =>
        f.name.endsWith('.mp3') || f.name.endsWith('.wav') ||
        f.name.endsWith('.flac') || f.name.endsWith('.m4a')
    );

    if (files.length === 0) return;

    for (const file of files) {
        try {
            const musicDir = await invoke('get_music_dir');
            const safeName = state.currentPlaylist.name.replace(/[/:]/g, '-');
            const destDir = `${musicDir}/${safeName}`;

            // For drag-drop, we use the file path directly
            const song = await invoke('add_song', {
                playlistId: state.currentPlaylist.id,
                title: file.name.replace(/\.[^.]+$/, ''),
                artist: 'Unknown Artist',
                filePath: file.path || file.name,
                duration: 0,
                artworkUrl: null,
            });

            state.currentPlaylist.songs.push(song);

            // Analyze loudness and persist
            invoke('analyze_loudness', { filePath: song.filePath }).then(db => {
                song.loudnessDb = db;
                invoke('update_song_loudness', {
                    playlistId: state.currentPlaylist.id,
                    songId: song.id,
                    loudnessDb: db,
                }).catch(() => {});
            }).catch(() => {});
        } catch (err) {
            showToast('Failed to add file: ' + err, true);
        }
    }

    renderPlaylistView();
    renderSidebar();
});
