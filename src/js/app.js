// Global state
const state = {
    playlists: [],
    currentPlaylist: null,
    selectedSongs: new Set(),
    currentView: 'welcome',
};

const { invoke } = window.__TAURI__.core;

// --- Custom dialogs (prompt/confirm don't work in Tauri WebView) ---

function showInputDialog(title, defaultValue = '') {
    return new Promise((resolve) => {
        const dialog = document.getElementById('input-dialog');
        const input = document.getElementById('dialog-input');
        const titleEl = document.getElementById('dialog-title');

        titleEl.textContent = title;
        input.value = defaultValue;
        dialog.style.display = 'flex';
        input.focus();
        input.select();

        function cleanup() {
            dialog.style.display = 'none';
            document.getElementById('dialog-ok').removeEventListener('click', onOk);
            document.getElementById('dialog-cancel').removeEventListener('click', onCancel);
            input.removeEventListener('keydown', onKey);
            dialog.querySelector('.dialog-backdrop').removeEventListener('click', onCancel);
        }

        function onOk() {
            const val = input.value.trim();
            cleanup();
            resolve(val || null);
        }

        function onCancel() {
            cleanup();
            resolve(null);
        }

        function onKey(e) {
            if (e.key === 'Enter') onOk();
            if (e.key === 'Escape') onCancel();
        }

        document.getElementById('dialog-ok').addEventListener('click', onOk);
        document.getElementById('dialog-cancel').addEventListener('click', onCancel);
        input.addEventListener('keydown', onKey);
        dialog.querySelector('.dialog-backdrop').addEventListener('click', onCancel);
    });
}

function showConfirmDialog(title) {
    return new Promise((resolve) => {
        const dialog = document.getElementById('confirm-dialog');
        const titleEl = document.getElementById('confirm-title');

        titleEl.textContent = title;
        dialog.style.display = 'flex';

        function cleanup() {
            dialog.style.display = 'none';
            document.getElementById('confirm-ok').removeEventListener('click', onOk);
            document.getElementById('confirm-cancel').removeEventListener('click', onCancel);
            dialog.querySelector('.dialog-backdrop').removeEventListener('click', onCancel);
        }

        function onOk() { cleanup(); resolve(true); }
        function onCancel() { cleanup(); resolve(false); }

        document.getElementById('confirm-ok').addEventListener('click', onOk);
        document.getElementById('confirm-cancel').addEventListener('click', onCancel);
        dialog.querySelector('.dialog-backdrop').addEventListener('click', onCancel);
    });
}

// --- View routing ---

function showView(name) {
    document.querySelectorAll('.view').forEach(v => v.classList.remove('active'));
    const view = document.getElementById(`${name}-view`);
    if (view) {
        view.classList.add('active');
        state.currentView = name;
    }
}

// Toast notifications
function showToast(message, isError = false) {
    const container = document.getElementById('toast-container');
    const toast = document.createElement('div');
    toast.className = `toast${isError ? ' error' : ''}`;
    toast.textContent = message;
    container.appendChild(toast);
    setTimeout(() => toast.remove(), 3000);
}

// Format duration
function formatDuration(seconds) {
    if (!seconds || isNaN(seconds)) return '0:00';
    const m = Math.floor(seconds / 60);
    const s = Math.floor(seconds % 60);
    return `${m}:${s.toString().padStart(2, '0')}`;
}

// Initialize app
async function init() {
    try {
        state.playlists = await invoke('load_playlists');
        renderSidebar();
    } catch (e) {
        showToast('Failed to load playlists: ' + e, true);
    }

    document.getElementById('btn-new-playlist').addEventListener('click', createNewPlaylist);
    document.getElementById('btn-import').addEventListener('click', () => showView('import'));

    // Settings link
    const settingsEl = document.createElement('div');
    settingsEl.id = 'btn-settings';
    settingsEl.textContent = 'Settings';
    settingsEl.addEventListener('click', () => {
        showView('settings');
        document.querySelectorAll('.playlist-item').forEach(el => el.classList.remove('active'));
        initSettings();
    });
    document.getElementById('sidebar').appendChild(settingsEl);

    document.addEventListener('click', () => {
        document.getElementById('context-menu').style.display = 'none';
        document.getElementById('playlist-context-menu').style.display = 'none';
    });

    document.addEventListener('keydown', handleKeyDown);

    initPlayer();
    initImport();
    initSearch();
}

async function createNewPlaylist() {
    const name = await showInputDialog('Playlist name:');
    if (!name) return;

    try {
        const playlist = await invoke('create_playlist', { name });
        state.playlists.push(playlist);
        renderSidebar();
        selectPlaylist(playlist.id);
    } catch (e) {
        showToast('Failed to create playlist: ' + e, true);
    }
}

function renderSidebar() {
    const list = document.getElementById('playlist-list');
    list.innerHTML = '';

    for (const p of state.playlists) {
        const el = document.createElement('div');
        el.className = 'playlist-item' + (state.currentPlaylist?.id === p.id ? ' active' : '');
        el.dataset.id = p.id;
        el.innerHTML = `
            <span>${escapeHtml(p.name)}</span>
            <span class="song-count">${p.songs.length}</span>
        `;
        el.addEventListener('click', () => selectPlaylist(p.id));
        el.addEventListener('contextmenu', (e) => showPlaylistContextMenu(e, p));
        list.appendChild(el);
    }
}

function selectPlaylist(id) {
    const playlist = state.playlists.find(p => p.id === id);
    if (!playlist) return;

    state.currentPlaylist = playlist;
    state.selectedSongs.clear();

    document.querySelectorAll('.playlist-item').forEach(el => {
        el.classList.toggle('active', el.dataset.id === id);
    });

    showView('playlist');
    renderPlaylistView();
}

function renderPlaylistView() {
    const p = state.currentPlaylist;
    if (!p) return;

    document.getElementById('playlist-title').textContent = p.name;
    document.getElementById('btn-delete-selected').style.display =
        state.selectedSongs.size > 0 ? '' : 'none';

    const list = document.getElementById('song-list');

    if (p.songs.length === 0) {
        list.innerHTML = '<div class="empty-state">No songs yet. Click "Add Song" to get started.</div>';
        return;
    }

    list.innerHTML = '';
    for (let i = 0; i < p.songs.length; i++) {
        const song = p.songs[i];
        const el = document.createElement('div');
        el.className = 'song-item';
        if (state.selectedSongs.has(song.id)) el.classList.add('selected');
        if (playerState.currentSong?.id === song.id && playerState.isPlaying) el.classList.add('playing');
        el.dataset.id = song.id;

        const artworkSrc = song.artworkUrl || '';
        const needsAnalysis = song.loudnessDb == null;
        el.innerHTML = `
            <span class="song-index">${i + 1}</span>
            <span class="song-play-btn">▶</span>
            ${artworkSrc ? `<img class="song-artwork" src="${escapeHtml(artworkSrc)}" alt="">` : '<div class="song-artwork"></div>'}
            <div class="song-info">
                <div class="song-title">${escapeHtml(song.title)}</div>
                <div class="song-artist">${escapeHtml(song.artist)}</div>
            </div>
            <span class="song-stats">${song.loudnessDb != null ? song.loudnessDb.toFixed(1) + ' dB' : ''}</span>
            ${needsAnalysis ? '<span class="song-analyze-btn" title="Missing loudness — click to analyze">⚡</span>' : ''}
            <span class="song-duration">${formatDuration(song.duration)}</span>
        `;

        el.querySelector('.song-play-btn').addEventListener('click', (e) => {
            e.stopPropagation();
            playNow(song, p);
        });

        if (needsAnalysis) {
            el.querySelector('.song-analyze-btn').addEventListener('click', (e) => {
                e.stopPropagation();
                analyzeSingleSong(song, p.id);
            });
        }
        el.addEventListener('dblclick', () => playNow(song, p));
        el.addEventListener('click', (e) => handleSongClick(e, song, p));
        el.addEventListener('contextmenu', (e) => showSongContextMenu(e, song));
        list.appendChild(el);
    }
}

function handleSongClick(e, song, playlist) {
    if (e.metaKey || e.ctrlKey) {
        // Multi-select
        if (state.selectedSongs.has(song.id)) {
            state.selectedSongs.delete(song.id);
        } else {
            state.selectedSongs.add(song.id);
        }
        renderPlaylistView();
    } else {
        // Single click = add to queue
        addToQueue(song, playlist);
    }
}

function showSongContextMenu(e, song) {
    e.preventDefault();
    e.stopPropagation();

    if (!state.selectedSongs.has(song.id)) {
        state.selectedSongs.clear();
        state.selectedSongs.add(song.id);
        renderPlaylistView();
    }

    const menu = document.getElementById('context-menu');
    menu.style.display = 'block';
    menu.style.left = e.clientX + 'px';
    menu.style.top = e.clientY + 'px';

    const newMenu = menu.cloneNode(true);
    menu.parentNode.replaceChild(newMenu, menu);

    newMenu.querySelector('[data-action="play"]').addEventListener('click', () => {
        playNow(song, state.currentPlaylist);
    });

    newMenu.querySelector('[data-action="remove"]').addEventListener('click', async () => {
        const ids = [...state.selectedSongs];
        try {
            await invoke('remove_songs', {
                playlistId: state.currentPlaylist.id,
                songIds: ids,
            });
            state.currentPlaylist.songs = state.currentPlaylist.songs.filter(s => !ids.includes(s.id));
            state.selectedSongs.clear();
            renderPlaylistView();
            renderSidebar();
        } catch (e) {
            showToast('Failed to remove songs: ' + e, true);
        }
    });

    newMenu.querySelector('[data-action="copy"]').addEventListener('click', () => {
        showCopyDialog();
    });
}

function showPlaylistContextMenu(e, playlist) {
    e.preventDefault();
    e.stopPropagation();

    const menu = document.getElementById('playlist-context-menu');
    menu.style.display = 'block';
    menu.style.left = e.clientX + 'px';
    menu.style.top = e.clientY + 'px';

    const newMenu = menu.cloneNode(true);
    menu.parentNode.replaceChild(newMenu, menu);

    newMenu.querySelector('[data-action="rename"]').addEventListener('click', async () => {
        const name = await showInputDialog('New name:', playlist.name);
        if (!name) return;
        try {
            await invoke('rename_playlist', { id: playlist.id, name });
            playlist.name = name;
            renderSidebar();
            if (state.currentPlaylist?.id === playlist.id) {
                document.getElementById('playlist-title').textContent = name;
            }
        } catch (e) {
            showToast('Failed to rename: ' + e, true);
        }
    });

    newMenu.querySelector('[data-action="delete"]').addEventListener('click', async () => {
        const confirmed = await showConfirmDialog(`Delete "${playlist.name}" and all its songs?`);
        if (!confirmed) return;
        try {
            await invoke('delete_playlist', { id: playlist.id });
            state.playlists = state.playlists.filter(p => p.id !== playlist.id);
            if (state.currentPlaylist?.id === playlist.id) {
                state.currentPlaylist = null;
                showView('welcome');
            }
            renderSidebar();
        } catch (e) {
            showToast('Failed to delete: ' + e, true);
        }
    });
}

async function showCopyDialog() {
    const others = state.playlists.filter(p => p.id !== state.currentPlaylist?.id);
    if (others.length === 0) {
        showToast('No other playlists to copy to');
        return;
    }
    const hint = others.map((p, i) => `${i + 1}. ${p.name}`).join('\n');
    const input = await showInputDialog('Copy to playlist number:\n' + hint);
    const idx = parseInt(input) - 1;
    if (isNaN(idx) || idx < 0 || idx >= others.length) return;

    try {
        await invoke('copy_songs', {
            fromPlaylistId: state.currentPlaylist.id,
            toPlaylistId: others[idx].id,
            songIds: [...state.selectedSongs],
        });
        state.playlists = await invoke('load_playlists');
        renderSidebar();
        showToast(`Copied to ${others[idx].name}`);
    } catch (e) {
        showToast('Failed to copy: ' + e, true);
    }
}

function handleKeyDown(e) {
    // Don't handle shortcuts if a dialog is open
    if (document.getElementById('input-dialog').style.display === 'flex' ||
        document.getElementById('confirm-dialog').style.display === 'flex') return;

    if (e.code === 'Space' && !['INPUT', 'TEXTAREA'].includes(e.target.tagName)) {
        e.preventDefault();
        togglePlayPause();
    }

    if ((e.key === 'Delete' || e.key === 'Backspace') &&
        !['INPUT', 'TEXTAREA'].includes(e.target.tagName) &&
        state.selectedSongs.size > 0 && state.currentPlaylist) {
        document.getElementById('context-menu').querySelector('[data-action="remove"]')?.click();
    }

    if ((e.metaKey || e.ctrlKey) && e.key === 'n') {
        e.preventDefault();
        createNewPlaylist();
    }

    if ((e.metaKey || e.ctrlKey) && e.key === 'i') {
        e.preventDefault();
        showView('import');
    }
}

async function analyzeSingleSong(song, playlistId) {
    showToast(`Analyzing "${song.title}"...`);
    try {
        if (song.loudnessDb == null) {
            const db = await invoke('analyze_loudness', { filePath: song.filePath });
            song.loudnessDb = db;
            await invoke('update_song_loudness', { playlistId, songId: song.id, loudnessDb: db });
        }
    } catch (_) {}
    showToast(`Analysis complete for "${song.title}"`);
    renderPlaylistView();
}

function escapeHtml(str) {
    const div = document.createElement('div');
    div.textContent = str;
    return div.innerHTML;
}

// Queue buttons
document.getElementById('btn-queue-block').addEventListener('click', () => {
    if (!state.currentPlaylist || state.currentPlaylist.songs.length === 0) return;
    addPlaylistAsBlock(state.currentPlaylist);
});

document.getElementById('btn-queue-shuffle').addEventListener('click', () => {
    if (!state.currentPlaylist || state.currentPlaylist.songs.length === 0) return;
    addPlaylistIndividually(state.currentPlaylist);
});

document.getElementById('btn-clear-queue').addEventListener('click', () => {
    playerState.queue = [];
    playerState.queueIndex = -1;
    playerState.currentSong = null;
    playerState.isPlaying = false;
    audio.pause();
    audio.src = '';
    updateNowPlayingBar();
    updateQueueCount();
    // Close the queue viewer panel
    const panel = document.getElementById('queue-viewer');
    if (panel) panel.classList.remove('open');
    renderPlaylistView();
    showToast('Queue cleared');
});

// Add song button
document.getElementById('btn-add-song').addEventListener('click', () => {
    if (!state.currentPlaylist) return;
    showView('add-song');
    initSearchView();
});

document.getElementById('btn-delete-selected').addEventListener('click', async () => {
    if (!state.currentPlaylist || state.selectedSongs.size === 0) return;
    const ids = [...state.selectedSongs];
    try {
        await invoke('remove_songs', {
            playlistId: state.currentPlaylist.id,
            songIds: ids,
        });
        state.currentPlaylist.songs = state.currentPlaylist.songs.filter(s => !ids.includes(s.id));
        state.selectedSongs.clear();
        renderPlaylistView();
        renderSidebar();
    } catch (e) {
        showToast('Failed to remove songs: ' + e, true);
    }
});

// Start the app
document.addEventListener('DOMContentLoaded', init);
