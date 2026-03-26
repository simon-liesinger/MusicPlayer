// Spotify import
let importTracks = [];
let importPlaylistName = '';

function initImport() {
    document.getElementById('btn-fetch-playlist').addEventListener('click', fetchSpotifyPlaylist);
    document.getElementById('btn-download-all').addEventListener('click', downloadAllTracks);

    document.getElementById('spotify-url-input').addEventListener('keydown', (e) => {
        if (e.key === 'Enter') fetchSpotifyPlaylist();
    });

    // Listen for download progress events
    if (window.__TAURI__?.event) {
        window.__TAURI__.event.listen('download-progress', (event) => {
            const { trackTitle, percent, status } = event.payload;
            updateTrackStatus(trackTitle, status, percent);
        });
    }
}

async function fetchSpotifyPlaylist() {
    const url = document.getElementById('spotify-url-input').value.trim();
    if (!url) return;

    const statusEl = document.getElementById('import-status');
    statusEl.style.display = 'block';
    statusEl.textContent = 'Fetching playlist...';
    statusEl.className = '';

    document.getElementById('import-tracks').style.display = 'none';
    document.getElementById('import-progress').style.display = 'none';

    try {
        const result = await invoke('fetch_spotify_playlist', { url });
        importTracks = result.tracks;
        importPlaylistName = result.name;

        statusEl.style.display = 'none';

        if (importTracks.length === 0) {
            statusEl.style.display = 'block';
            statusEl.textContent = 'No tracks found in playlist.';
            return;
        }

        document.getElementById('import-tracks-count').textContent =
            `${importTracks.length} tracks in "${importPlaylistName}"`;
        document.getElementById('import-tracks').style.display = 'block';

        renderImportTracks();
    } catch (e) {
        statusEl.textContent = 'Error: ' + e;
        statusEl.style.display = 'block';
    }
}

function renderImportTracks() {
    const list = document.getElementById('import-tracks-list');
    list.innerHTML = '';

    for (const track of importTracks) {
        const el = document.createElement('div');
        el.className = 'import-track';
        el.dataset.title = track.title;
        el.innerHTML = `
            ${track.artworkUrl ? `<img src="${escapeHtml(track.artworkUrl)}" alt="">` : '<div style="width:40px;height:40px;background:var(--bg-tertiary);border-radius:4px"></div>'}
            <div class="track-info">
                <div class="track-title">${escapeHtml(track.title)}</div>
                <div class="track-artist">${escapeHtml(track.artist)}</div>
            </div>
            <div class="track-status" data-title="${escapeHtml(track.title)}">Pending</div>
        `;
        list.appendChild(el);
    }
}

async function downloadAllTracks() {
    if (importTracks.length === 0) return;

    // Create playlist first
    let playlist;
    try {
        playlist = await invoke('create_playlist', { name: importPlaylistName });
        state.playlists.push(playlist);
        renderSidebar();
    } catch (e) {
        showToast('Failed to create playlist: ' + e, true);
        return;
    }

    const btn = document.getElementById('btn-download-all');
    btn.disabled = true;
    btn.textContent = 'Downloading...';

    document.getElementById('import-progress').style.display = 'block';

    let completed = 0;
    const total = importTracks.length;
    let musicDir;

    try {
        musicDir = await invoke('get_music_dir');
    } catch (e) {
        showToast('Failed to get music dir: ' + e, true);
        return;
    }

    const safeName = importPlaylistName.replace(/[/:]/g, '-');
    const outputDir = `${musicDir}/${safeName}`;

    const allowYoutube = localStorage.getItem('allowYoutube') === 'true';

    for (const track of importTracks) {
        const query = `${track.title} ${track.artist}`;
        updateTrackStatus(track.title, 'searching', 0);
        document.getElementById('import-progress-text').textContent =
            `Downloading ${completed + 1}/${total}: ${track.title}`;
        document.getElementById('import-progress-bar').style.width =
            `${(completed / total) * 100}%`;

        try {
            // Search SoundCloud first, then fall back to YouTube if allowed
            let results = await invoke('search_track', { query, source: 'soundcloud' });
            let usedYoutube = false;
            if (results.length === 0 && allowYoutube) {
                results = await invoke('search_track', { query, source: 'youtube' });
                usedYoutube = true;
            }
            if (results.length === 0) {
                updateTrackStatus(track.title, 'error', 0);
                completed++;
                continue;
            }

            // Try downloading; if it fails (e.g. sample preview) and YouTube is allowed,
            // retry with YouTube results.
            updateTrackStatus(track.title, 'downloading', 0);
            let filePath;
            try {
                filePath = await invoke('download_track', {
                    url: results[0].url,
                    outputDir,
                    title: `${track.artist} - ${track.title}`,
                });
            } catch (dlErr) {
                if (!usedYoutube && allowYoutube) {
                    // SoundCloud failed — try YouTube
                    updateTrackStatus(track.title, 'searching', 0);
                    const ytResults = await invoke('search_track', { query, source: 'youtube' });
                    if (ytResults.length === 0) throw dlErr;
                    updateTrackStatus(track.title, 'downloading', 0);
                    filePath = await invoke('download_track', {
                        url: ytResults[0].url,
                        outputDir,
                        title: `${track.artist} - ${track.title}`,
                    });
                } else {
                    throw dlErr;
                }
            }

            // Add to playlist
            const song = await invoke('add_song', {
                playlistId: playlist.id,
                title: track.title,
                artist: track.artist,
                filePath,
                duration: track.durationMs / 1000,
                artworkUrl: track.artworkUrl || null,
            });

            playlist.songs.push(song);
            updateTrackStatus(track.title, 'done', 100);

            // Analyze loudness in background
            const pid = playlist.id;
            invoke('analyze_loudness', { filePath }).then(db => {
                song.loudnessDb = db;
                invoke('update_song_loudness', { playlistId: pid, songId: song.id, loudnessDb: db }).catch(() => {});
            }).catch(() => {});

        } catch (e) {
            updateTrackStatus(track.title, 'error', 0);
            console.error(`Failed to download ${track.title}:`, e);
        }

        completed++;
    }

    document.getElementById('import-progress-text').textContent =
        `Done! ${completed} tracks processed.`;
    document.getElementById('import-progress-bar').style.width = '100%';
    btn.disabled = false;
    btn.textContent = 'Download All';

    // Update sidebar with final song count
    renderSidebar();
    showToast(`Imported ${playlist.songs.length} songs to "${importPlaylistName}"`);
}

function updateTrackStatus(title, status, percent) {
    const el = document.querySelector(`.track-status[data-title="${CSS.escape(title)}"]`);
    if (!el) return;

    el.className = 'track-status';
    switch (status) {
        case 'searching':
            el.textContent = 'Searching...';
            break;
        case 'downloading':
            el.textContent = percent > 0 ? `${Math.round(percent)}%` : 'Downloading...';
            break;
        case 'done':
        case 'complete':
            el.textContent = 'Done';
            el.classList.add('done');
            break;
        case 'error':
            el.textContent = 'Failed';
            el.classList.add('error');
            break;
        default:
            el.textContent = status;
    }
}
