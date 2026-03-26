// Player state
const playerState = {
    currentSong: null,
    isPlaying: false,
    repeat: 'none', // 'none' or 'all'
    queue: [],       // Array of { song, sourcePlaylistId, sourcePlaylistName }
    queueIndex: -1,
    userVolume: 1.0,
    normGain: 1.0,   // Normalization multiplier
};

const audio = document.getElementById('audio-element');

function initPlayer() {
    audio.addEventListener('ended', onTrackEnded);
    audio.addEventListener('timeupdate', updateProgress);
    audio.addEventListener('loadedmetadata', onMetadataLoaded);

    // Now playing bar controls
    document.getElementById('btn-play').addEventListener('click', togglePlayPause);
    document.getElementById('btn-prev').addEventListener('click', playPrev);
    document.getElementById('btn-next').addEventListener('click', playNext);
    document.getElementById('btn-repeat').addEventListener('click', toggleRepeat);
    document.getElementById('btn-queue').addEventListener('click', toggleQueueViewer);

    // Volume — direct audio.volume (no Web Audio API)
    document.getElementById('volume-slider').addEventListener('input', (e) => {
        playerState.userVolume = e.target.value / 100;
        applyVolume();
    });

    // Seek bar click
    document.getElementById('np-seek-bar').addEventListener('click', (e) => {
        const rect = e.currentTarget.getBoundingClientRect();
        const pct = (e.clientX - rect.left) / rect.width;
        audio.currentTime = pct * audio.duration;
    });

    // Now playing info click -> open modal
    document.getElementById('np-info').addEventListener('click', openNowPlayingModal);
    document.getElementById('modal-backdrop').addEventListener('click', closeNowPlayingModal);

    // Modal controls
    document.getElementById('modal-play').addEventListener('click', togglePlayPause);
    document.getElementById('modal-prev').addEventListener('click', playPrev);
    document.getElementById('modal-next').addEventListener('click', playNext);

    document.getElementById('modal-seek-bar').addEventListener('click', (e) => {
        const rect = e.currentTarget.getBoundingClientRect();
        const pct = (e.clientX - rect.left) / rect.width;
        audio.currentTime = pct * audio.duration;
    });

    audio.addEventListener('error', (e) => {
        console.error('Audio error:', audio.error?.message, audio.error?.code, 'src:', audio.src);
    });
}

// Combine user volume and normalization into audio.volume
function applyVolume() {
    audio.volume = Math.max(0, Math.min(1, playerState.userVolume * playerState.normGain));
}

// --- Queue management ---

function playNow(song, playlist) {
    playerState.queue = [{
        song,
        sourcePlaylistId: playlist.id,
        sourcePlaylistName: playlist.name,
    }];
    playerState.queueIndex = 0;
    startPlayback(song, playlist.id);
}

function addToQueue(song, playlist) {
    const item = {
        song,
        sourcePlaylistId: playlist.id,
        sourcePlaylistName: playlist.name,
    };

    if (playerState.queue.length === 0) {
        // Queue empty — start playing immediately
        playerState.queue = [item];
        playerState.queueIndex = 0;
        startPlayback(song, playlist.id);
        showToast(`Playing "${song.title}"`);
        return;
    }

    // Insert at random position after current
    const afterCurrent = playerState.queueIndex + 1;
    const insertAt = afterCurrent + Math.floor(Math.random() * (playerState.queue.length - afterCurrent + 1));
    playerState.queue.splice(insertAt, 0, item);
    showToast(`Queued "${song.title}"`);
    updateQueueCount();
    renderQueueViewer();
}

function addPlaylistAsBlock(playlist) {
    const songs = [...playlist.songs];
    // Shuffle the block
    for (let i = songs.length - 1; i > 0; i--) {
        const j = Math.floor(Math.random() * (i + 1));
        [songs[i], songs[j]] = [songs[j], songs[i]];
    }

    const items = songs.map(song => ({
        song,
        sourcePlaylistId: playlist.id,
        sourcePlaylistName: playlist.name,
    }));

    if (playerState.queue.length === 0) {
        playerState.queue = items;
        playerState.queueIndex = 0;
        startPlayback(items[0].song, playlist.id);
        showToast(`Playing "${playlist.name}" (${songs.length} songs)`);
    } else {
        // Insert block at random position after current
        const afterCurrent = playerState.queueIndex + 1;
        const insertAt = afterCurrent + Math.floor(Math.random() * (playerState.queue.length - afterCurrent + 1));
        playerState.queue.splice(insertAt, 0, ...items);
        showToast(`Queued "${playlist.name}" as block (${songs.length} songs)`);
    }
    updateQueueCount();
    renderQueueViewer();
}

function addPlaylistIndividually(playlist) {
    const songs = [...playlist.songs];
    let addedCount = 0;

    if (playerState.queue.length === 0) {
        // Shuffle all and start playing
        for (let i = songs.length - 1; i > 0; i--) {
            const j = Math.floor(Math.random() * (i + 1));
            [songs[i], songs[j]] = [songs[j], songs[i]];
        }
        playerState.queue = songs.map(song => ({
            song,
            sourcePlaylistId: playlist.id,
            sourcePlaylistName: playlist.name,
        }));
        playerState.queueIndex = 0;
        startPlayback(playerState.queue[0].song, playlist.id);
        addedCount = songs.length;
    } else {
        // Insert each song at a random position after current
        for (const song of songs) {
            const afterCurrent = playerState.queueIndex + 1;
            const insertAt = afterCurrent + Math.floor(Math.random() * (playerState.queue.length - afterCurrent + 1));
            playerState.queue.splice(insertAt, 0, {
                song,
                sourcePlaylistId: playlist.id,
                sourcePlaylistName: playlist.name,
            });
            addedCount++;
        }
    }

    showToast(`Queued ${addedCount} songs from "${playlist.name}"`);
    updateQueueCount();
    renderQueueViewer();
}

function reshuffleQueue() {
    // Reshuffle all items in the queue for a fresh loop
    const items = [...playerState.queue];
    for (let i = items.length - 1; i > 0; i--) {
        const j = Math.floor(Math.random() * (i + 1));
        [items[i], items[j]] = [items[j], items[i]];
    }
    playerState.queue = items;
    playerState.queueIndex = -1; // Will be set to 0 by the caller
    renderQueueViewer();
}

function removeFromQueue(index) {
    if (index < 0 || index >= playerState.queue.length) return;
    if (index === playerState.queueIndex) return; // Can't remove currently playing

    playerState.queue.splice(index, 1);
    // Adjust queueIndex if needed
    if (index < playerState.queueIndex) {
        playerState.queueIndex--;
    }
    updateQueueCount();
    renderQueueViewer();
}

async function startPlayback(song, playlistId) {
    playerState.currentSong = song;

    try {
        const filePath = await invoke('get_song_path', {
            playlistId,
            songId: song.id,
        });

        const assetUrl = window.__TAURI__.core.convertFileSrc(filePath);
        audio.src = assetUrl;

        applyNormalization(song);

        await audio.play();
        playerState.isPlaying = true;
        updateNowPlayingBar();
        updateQueueCount();
        renderPlaylistView();
        renderQueueViewer();
    } catch (e) {
        showToast('Failed to play: ' + e, true);
    }
}

// --- Normalization ---

function applyNormalization(song) {
    const targetDb = -20.0;
    const loudnessDb = song.loudnessDb;

    if (loudnessDb != null) {
        let adjustDb = targetDb - loudnessDb;
        adjustDb = Math.max(-6, Math.min(12, adjustDb));
        playerState.normGain = Math.pow(10, adjustDb / 20);
    } else {
        playerState.normGain = 1.0;
    }
    applyVolume();
}

// --- Playback controls ---

function togglePlayPause() {
    if (!playerState.currentSong) return;

    if (playerState.isPlaying) {
        audio.pause();
        playerState.isPlaying = false;
    } else {
        audio.play();
        playerState.isPlaying = true;
    }
    updatePlayButton();
    renderPlaylistView();
}

function playNext() {
    if (playerState.queue.length === 0) return;

    let nextIdx = playerState.queueIndex + 1;
    if (nextIdx >= playerState.queue.length) {
        if (playerState.repeat === 'all') {
            reshuffleQueue();
            nextIdx = 0;
        } else {
            playerState.isPlaying = false;
            updatePlayButton();
            return;
        }
    }

    const item = playerState.queue[nextIdx];
    playerState.queueIndex = nextIdx;
    startPlayback(item.song, item.sourcePlaylistId);
}

function playPrev() {
    if (playerState.queue.length === 0) return;

    if (audio.currentTime > 3) {
        audio.currentTime = 0;
        return;
    }

    let prevIdx = playerState.queueIndex - 1;
    if (prevIdx < 0) {
        if (playerState.repeat === 'all') {
            prevIdx = playerState.queue.length - 1;
        } else {
            audio.currentTime = 0;
            return;
        }
    }

    const item = playerState.queue[prevIdx];
    playerState.queueIndex = prevIdx;
    startPlayback(item.song, item.sourcePlaylistId);
}

function toggleRepeat() {
    playerState.repeat = playerState.repeat === 'none' ? 'all' : 'none';
    const btn = document.getElementById('btn-repeat');
    btn.classList.toggle('active', playerState.repeat === 'all');
}

function onTrackEnded() {
    playNext();
}

function onMetadataLoaded() {
    updateNowPlayingBar();
}

// --- UI updates ---

function updateProgress() {
    if (!audio.duration) return;

    const pct = (audio.currentTime / audio.duration) * 100;
    document.getElementById('np-seek-fill').style.width = pct + '%';
    document.getElementById('np-time-current').textContent = formatDuration(audio.currentTime);
    document.getElementById('np-time-total').textContent = formatDuration(audio.duration);

    document.getElementById('modal-seek-fill').style.width = pct + '%';
    document.getElementById('modal-time-current').textContent = formatDuration(audio.currentTime);
    document.getElementById('modal-time-total').textContent = formatDuration(audio.duration);
}

function updateNowPlayingBar() {
    const bar = document.getElementById('now-playing-bar');
    const appEl = document.getElementById('app');
    const song = playerState.currentSong;
    if (!song) {
        bar.style.display = 'none';
        appEl.classList.remove('has-player');
        return;
    }

    bar.style.display = 'flex';
    appEl.classList.add('has-player');

    document.getElementById('np-title').textContent = song.title;
    document.getElementById('np-artist').textContent = song.artist;

    const artwork = document.getElementById('np-artwork');
    if (song.artworkUrl) {
        artwork.src = song.artworkUrl;
        artwork.style.display = '';
    } else {
        artwork.style.display = 'none';
    }

    updatePlayButton();
    updateQueueCount();
}

function updatePlayButton() {
    const icon = playerState.isPlaying ? '⏸' : '▶';
    document.getElementById('btn-play').textContent = icon;
    document.getElementById('modal-play').textContent = icon;
}

function updateQueueCount() {
    const el = document.getElementById('queue-count');
    if (!el) return;
    const remaining = playerState.queue.length - playerState.queueIndex - 1;
    el.textContent = remaining > 0 ? remaining : '';
}

// --- Queue viewer ---

function toggleQueueViewer() {
    const panel = document.getElementById('queue-viewer');
    if (!panel) return;
    panel.classList.toggle('open');
    if (panel.classList.contains('open')) {
        renderQueueViewer();
    }
}

function renderQueueViewer() {
    const list = document.getElementById('queue-list');
    if (!list) return;

    list.innerHTML = '';

    for (let i = 0; i < playerState.queue.length; i++) {
        const item = playerState.queue[i];
        const el = document.createElement('div');
        el.className = 'queue-item' + (i === playerState.queueIndex ? ' current' : '');
        el.innerHTML = `
            <div class="queue-item-info">
                <div class="queue-item-title">${escapeHtml(item.song.title)}</div>
                <div class="queue-item-meta">${escapeHtml(item.song.artist)} · ${escapeHtml(item.sourcePlaylistName)}</div>
            </div>
            ${i !== playerState.queueIndex ? '<button class="queue-item-remove" title="Remove">×</button>' : '<span class="queue-item-playing">▶</span>'}
        `;

        if (i !== playerState.queueIndex) {
            el.querySelector('.queue-item-remove').addEventListener('click', (e) => {
                e.stopPropagation();
                removeFromQueue(i);
            });
        }

        list.appendChild(el);
    }
}

// --- Modal ---

function openNowPlayingModal() {
    if (!playerState.currentSong) return;

    const modal = document.getElementById('now-playing-modal');
    modal.style.display = 'flex';

    const song = playerState.currentSong;
    document.getElementById('modal-title').textContent = song.title;
    document.getElementById('modal-artist').textContent = song.artist;

    const artwork = document.getElementById('modal-artwork');
    artwork.src = song.artworkUrl || '';
    artwork.style.display = song.artworkUrl ? '' : 'none';
}

function closeNowPlayingModal() {
    document.getElementById('now-playing-modal').style.display = 'none';
}
