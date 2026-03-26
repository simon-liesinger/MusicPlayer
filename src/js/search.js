// Add song / search functionality

function initSearch() {
    document.getElementById('btn-search').addEventListener('click', performSearch);
    document.getElementById('btn-import-local').addEventListener('click', importLocalFiles);

    document.getElementById('search-input').addEventListener('keydown', (e) => {
        if (e.key === 'Enter') performSearch();
    });
}

function initSearchView() {
    document.getElementById('search-input').value = '';
    document.getElementById('search-results').innerHTML = '';
    document.getElementById('download-status').style.display = 'none';
    document.getElementById('search-input').focus();
}

async function performSearch() {
    const query = document.getElementById('search-input').value.trim();
    if (!query) return;

    const resultsEl = document.getElementById('search-results');
    resultsEl.innerHTML = '<div class="empty-state">Searching...</div>';

    try {
        const results = await invoke('search_track', { query });

        if (results.length === 0) {
            resultsEl.innerHTML = '<div class="empty-state">No results found.</div>';
            return;
        }

        resultsEl.innerHTML = '';
        for (const result of results) {
            const el = document.createElement('div');
            el.className = 'search-result';
            el.innerHTML = `
                <div class="result-info">
                    <div class="result-title">${escapeHtml(result.title)}</div>
                    <div class="result-channel">${escapeHtml(result.channel)}</div>
                </div>
                <span class="result-duration">${formatDuration(result.duration)}</span>
            `;
            el.addEventListener('click', () => downloadResult(result));
            resultsEl.appendChild(el);
        }
    } catch (e) {
        resultsEl.innerHTML = `<div class="empty-state">Search failed: ${escapeHtml(String(e))}</div>`;
    }
}

async function downloadResult(result) {
    if (!state.currentPlaylist) {
        showToast('Select a playlist first', true);
        return;
    }

    const statusEl = document.getElementById('download-status');
    statusEl.style.display = 'block';
    statusEl.textContent = `Downloading "${result.title}"...`;

    try {
        const musicDir = await invoke('get_music_dir');
        const safeName = state.currentPlaylist.name.replace(/[/:]/g, '-');
        const outputDir = `${musicDir}/${safeName}`;

        const filePath = await invoke('download_track', {
            url: result.url,
            outputDir,
            title: result.title,
        });

        // Parse title/artist from result
        let title = result.title;
        let artist = result.channel;

        // Try to split "Artist - Title" format
        const parts = result.title.split(' - ');
        if (parts.length >= 2) {
            artist = parts[0].trim();
            title = parts.slice(1).join(' - ').trim();
        }

        const song = await invoke('add_song', {
            playlistId: state.currentPlaylist.id,
            title,
            artist,
            filePath,
            duration: result.duration,
            artworkUrl: null,
        });

        state.currentPlaylist.songs.push(song);
        renderSidebar();

        statusEl.textContent = `Downloaded "${title}"!`;
        document.getElementById('search-input').value = '';
        document.getElementById('search-results').innerHTML = '';
        setTimeout(() => { statusEl.style.display = 'none'; }, 2000);

        // Analyze loudness in background and persist
        const pid = state.currentPlaylist.id;
        invoke('analyze_loudness', { filePath }).then(db => {
            song.loudnessDb = db;
            invoke('update_song_loudness', { playlistId: pid, songId: song.id, loudnessDb: db }).catch(() => {});
        }).catch(() => {});

    } catch (e) {
        statusEl.textContent = `Download failed: ${e}`;
    }
}

async function importLocalFiles() {
    if (!state.currentPlaylist) {
        showToast('Select a playlist first', true);
        return;
    }

    try {
        const { open } = window.__TAURI__.dialog;
        const files = await open({
            multiple: true,
            filters: [{
                name: 'Audio',
                extensions: ['mp3', 'wav', 'flac', 'm4a', 'ogg', 'aac'],
            }],
        });

        if (!files || files.length === 0) return;

        const fileList = Array.isArray(files) ? files : [files];

        for (const filePath of fileList) {
            const path = typeof filePath === 'string' ? filePath : filePath.path;
            const fileName = path.split('/').pop().split('\\').pop().replace(/\.[^.]+$/, '');

            let title = fileName;
            let artist = 'Unknown Artist';

            const parts = fileName.split(' - ');
            if (parts.length >= 2) {
                artist = parts[0].trim();
                title = parts.slice(1).join(' - ').trim();
            }

            try {
                const song = await invoke('add_song', {
                    playlistId: state.currentPlaylist.id,
                    title,
                    artist,
                    filePath: path,
                    duration: 0,
                    artworkUrl: null,
                });

                state.currentPlaylist.songs.push(song);

                // Analyze loudness in background
                const pid = state.currentPlaylist.id;
                invoke('analyze_loudness', { filePath: path }).then(db => {
                    song.loudnessDb = db;
                    invoke('update_song_loudness', { playlistId: pid, songId: song.id, loudnessDb: db }).catch(() => {});
                }).catch(() => {});
            } catch (e) {
                showToast(`Failed to add ${fileName}: ${e}`, true);
            }
        }

        renderPlaylistView();
        renderSidebar();
        showToast(`Added ${fileList.length} file(s)`);
    } catch (e) {
        if (String(e).includes('cancelled')) return;
        showToast('Failed to open files: ' + e, true);
    }
}
