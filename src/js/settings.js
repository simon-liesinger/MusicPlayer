// Settings panel

async function initSettings() {
    // Check yt-dlp
    const ytdlpStatus = document.getElementById('ytdlp-status');
    try {
        const path = await invoke('find_ytdlp');
        ytdlpStatus.textContent = `Found: ${path}`;
        ytdlpStatus.style.color = 'var(--accent)';
    } catch (e) {
        ytdlpStatus.textContent = e;
        ytdlpStatus.style.color = 'var(--danger)';
    }

    // Check Spotify config
    const configured = await invoke('is_spotify_configured');
    const configStatus = document.getElementById('spotify-config-status');
    const clearBtn = document.getElementById('btn-clear-spotify');

    if (configured) {
        configStatus.textContent = 'Spotify API configured';
        configStatus.style.color = 'var(--accent)';
        clearBtn.style.display = '';
    } else {
        configStatus.textContent = 'Not configured (using scraper)';
        configStatus.style.color = 'var(--text-muted)';
        clearBtn.style.display = 'none';
    }

    // Save button
    document.getElementById('btn-save-spotify').onclick = async () => {
        const clientId = document.getElementById('spotify-client-id').value.trim();
        const clientSecret = document.getElementById('spotify-client-secret').value.trim();
        if (!clientId || !clientSecret) {
            showToast('Both fields required', true);
            return;
        }
        try {
            await invoke('configure_spotify_api', { clientId, clientSecret });
            showToast('Spotify API configured');
            initSettings();
        } catch (e) {
            showToast('Failed: ' + e, true);
        }
    };

    // Clear button
    document.getElementById('btn-clear-spotify').onclick = async () => {
        try {
            await invoke('clear_spotify_credentials');
            document.getElementById('spotify-client-id').value = '';
            document.getElementById('spotify-client-secret').value = '';
            showToast('Spotify credentials cleared');
            initSettings();
        } catch (e) {
            showToast('Failed: ' + e, true);
        }
    };

    // YouTube fallback toggle
    const ytToggle = document.getElementById('allow-youtube');
    ytToggle.checked = localStorage.getItem('allowYoutube') === 'true';
    ytToggle.onchange = (e) => {
        localStorage.setItem('allowYoutube', e.target.checked ? 'true' : 'false');
    };

    // Re-analyze buttons
    document.getElementById('btn-reanalyze-all').onclick = reanalyzeAllSongs;

    // Check update button
    document.getElementById('btn-check-update').onclick = checkForUpdate;

    // Version info
    document.getElementById('update-status').textContent = 'Current version: 1.0.0';
}

function initBpmSettings() {
    const bpm = playerState.bpmSettings;

    document.getElementById('bpm-enabled').checked = bpm.enabled;
    document.getElementById('bpm-min').value = bpm.minBpm;
    document.getElementById('bpm-min-val').textContent = bpm.minBpm;
    document.getElementById('bpm-max').value = bpm.maxBpm;
    document.getElementById('bpm-max-val').textContent = bpm.maxBpm;
    document.getElementById('bpm-target').value = bpm.targetBpm;
    document.getElementById('bpm-target-val').textContent = bpm.targetBpm;

    document.getElementById('bpm-enabled').onchange = (e) => {
        playerState.bpmSettings.enabled = e.target.checked;
        if (playerState.currentSong) applyBpmScaling(playerState.currentSong);
    };

    document.getElementById('bpm-min').oninput = (e) => {
        const val = parseInt(e.target.value);
        playerState.bpmSettings.minBpm = val;
        document.getElementById('bpm-min-val').textContent = val;
    };

    document.getElementById('bpm-max').oninput = (e) => {
        const val = parseInt(e.target.value);
        playerState.bpmSettings.maxBpm = val;
        document.getElementById('bpm-max-val').textContent = val;
    };

    document.getElementById('bpm-target').oninput = (e) => {
        const val = parseInt(e.target.value);
        playerState.bpmSettings.targetBpm = val;
        document.getElementById('bpm-target-val').textContent = val;
        if (playerState.currentSong) applyBpmScaling(playerState.currentSong);
    };
}

async function reanalyzeAllSongs() {
    const btn = document.getElementById('btn-reanalyze-all');
    const statusEl = document.getElementById('reanalyze-status');
    btn.disabled = true;

    let totalSongs = 0;
    for (const p of state.playlists) {
        totalSongs += p.songs.length;
    }

    if (totalSongs === 0) {
        statusEl.textContent = 'No songs to analyze.';
        btn.disabled = false;
        return;
    }

    let analyzed = 0;
    let failed = 0;

    for (const playlist of state.playlists) {
        for (const song of playlist.songs) {
            statusEl.textContent = `Analyzing ${analyzed + 1}/${totalSongs}: ${song.title}`;
            try {
                const db = await invoke('analyze_loudness', { filePath: song.filePath });
                song.loudnessDb = db;
                await invoke('update_song_loudness', {
                    playlistId: playlist.id,
                    songId: song.id,
                    loudnessDb: db,
                });
                analyzed++;
            } catch (e) {
                failed++;
                analyzed++;
            }
        }
    }

    statusEl.textContent = `Done! Analyzed ${analyzed - failed}/${totalSongs} songs.` +
        (failed > 0 ? ` ${failed} failed.` : '');
    statusEl.style.color = failed > 0 ? 'var(--text-muted)' : 'var(--accent)';
    btn.disabled = false;
}

async function reanalyzeAllBpm() {
    const btn = document.getElementById('btn-reanalyze-bpm');
    const statusEl = document.getElementById('reanalyze-bpm-status');
    btn.disabled = true;

    let totalSongs = 0;
    for (const p of state.playlists) {
        totalSongs += p.songs.length;
    }

    if (totalSongs === 0) {
        statusEl.textContent = 'No songs to analyze.';
        btn.disabled = false;
        return;
    }

    let analyzed = 0;
    let failed = 0;

    for (const playlist of state.playlists) {
        for (const song of playlist.songs) {
            statusEl.textContent = `BPM ${analyzed + 1}/${totalSongs}: ${song.title}`;
            try {
                const result = await invoke('analyze_bpm', { filePath: song.filePath });
                song.bpm = result.bpm;
                song.bpmConfidence = result.confidence;
                await invoke('update_song_bpm', {
                    playlistId: playlist.id,
                    songId: song.id,
                    bpm: result.bpm,
                    confidence: result.confidence,
                });
                analyzed++;
            } catch (e) {
                failed++;
                analyzed++;
            }
        }
    }

    statusEl.textContent = `Done! Detected BPM for ${analyzed - failed}/${totalSongs} songs.` +
        (failed > 0 ? ` ${failed} failed.` : '');
    statusEl.style.color = failed > 0 ? 'var(--text-muted)' : 'var(--accent)';
    btn.disabled = false;
}

async function checkForUpdate() {
    const statusEl = document.getElementById('update-status');
    statusEl.textContent = 'Checking for updates...';

    try {
        const info = await invoke('check_update');
        if (info.available) {
            statusEl.innerHTML = `Update available: v${escapeHtml(info.version)}<br>` +
                `<a href="#" onclick="window.__TAURI__.opener.openUrl('${escapeHtml(info.downloadUrl)}')" style="color:var(--accent)">Download</a>`;
        } else {
            statusEl.textContent = 'You\'re up to date! (v' + info.version + ')';
        }
    } catch (e) {
        statusEl.textContent = 'Failed to check: ' + e;
    }
}
