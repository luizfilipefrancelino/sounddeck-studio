// SoundDeck Studio — Frontend Controller (Tauri v2 + Vanilla ES6)
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const appState = {
  currentView: 'deck',
  profilesData: null,
  activeProfile: null,
  sounds: [],
  categories: [],
  selectedCategory: 'Todas',
  onlyFavorites: false,
  searchQuery: '',
  devices: [],
  routing: null,
  mixer: null,
  editingButtonSlot: null,
  editingButtonId: null,
  editingSoundId: null,
  dragSourceSlot: null,
};

const $ = (id) => document.getElementById(id);

const STUDIO_SVGS = {
  volume: '<polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/>',
  mic: '<path d="M12 1a3 3 0 0 0-3 3v8a3 3 0 0 0 6 0V4a3 3 0 0 0-3-3z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><line x1="12" y1="19" x2="12" y2="23"/><line x1="8" y1="23" x2="16" y2="23"/>',
  music: '<path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/>',
  zap: '<polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/>',
  gamepad: '<line x1="6" y1="12" x2="10" y2="12"/><line x1="8" y1="10" x2="8" y2="14"/><line x1="15" y1="13" x2="15.01" y2="13"/><line x1="18" y1="11" x2="18.01" y2="11"/><rect x="2" y="6" width="20" height="12" rx="4"/>',
  star: '<polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/>',
  radio: '<circle cx="12" cy="12" r="2"/><path d="M16.24 7.76a6 6 0 0 1 0 8.49m-8.48-.01a6 6 0 0 1 0-8.49"/>',
  play: '<polygon points="6 3 20 12 6 21 6 3"/>',
  headphones: '<path d="M3 18v-6a9 9 0 0 1 18 0v6"/><path d="M21 19a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3zM3 19a2 2 0 0 0 2 2h1a2 2 0 0 0 2-2v-3a2 2 0 0 0-2-2H3z"/>',
  edit: '<path d="M12 20h9"/><path d="M16.5 3.5a2.121 2.121 0 0 1 3 3L7 19l-4 1 1-4L16.5 3.5z"/>',
  trash: '<polyline points="3 6 5 6 21 6"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/>',
  sparkles: '<path d="M12 3l1.9 5.8L20 10.7l-5.2 3.2L16.4 20 12 16.5 7.6 20l1.6-6.1L4 10.7l6.1-1.9z"/>',
  disc: '<circle cx="12" cy="12" r="10"/><circle cx="12" cy="12" r="3"/>',
  bell: '<path d="M18 8A6 6 0 0 0 6 8c0 7-3 9-3 9h18s-3-2-3-9"/><path d="M13.73 21a2 2 0 0 1-3.46 0"/>',
};

const EMOJI_TO_SVG = {
  '🔊': 'volume',
  '🎵': 'music',
  '⚡': 'zap',
  '🎮': 'gamepad',
  '⭐': 'star',
  '🎙️': 'mic',
  '🟣': 'radio',
  '▶️': 'play',
  '😂': 'sparkles',
  '🎭': 'disc',
  '🎧': 'headphones',
};

function renderIcon(iconVal, size = 16) {
  const key = EMOJI_TO_SVG[iconVal] || iconVal;
  if (STUDIO_SVGS[key]) {
    return `<svg class="svg-icon" style="width:${size}px;height:${size}px" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">${STUDIO_SVGS[key]}</svg>`;
  }
  return `<span>${iconVal || ''}</span>`;
}

function showToast(msg, isError = false) {
  const container = $('toastContainer');
  const el = document.createElement('div');
  el.className = `toast ${isError ? 'error' : ''}`;
  el.textContent = msg;
  container.appendChild(el);
  setTimeout(() => el.remove(), 3600);
}

function formatDuration(ms) {
  if (!ms) return '0.0s';
  const sec = ms / 1000;
  return sec < 60 ? `${sec.toFixed(1)}s` : `${Math.floor(sec / 60)}m ${Math.floor(sec % 60)}s`;
}

// ---------------- NAVEGAÇÃO ----------------
function switchView(view) {
  appState.currentView = view;
  document.querySelectorAll('.nav-item').forEach((btn) => {
    btn.classList.toggle('active', btn.dataset.view === view);
  });

  const viewMap = {
    deck: ['view-deck', 'Soundboard'],
    library: ['view-library', 'Meus Sons'],
    favorites: ['view-library', 'Favoritos'],
    categories: ['view-library', 'Categorias'],
    myinstants: ['view-myinstants', 'MyInstants Explorer'],
    devices: ['view-devices', 'Dispositivos de Áudio & Mixer'],
    obs: ['view-obs', 'Configuração para Live (OBS)'],
    decks: ['view-decks', 'Stream Decks & Controladores'],
    settings: ['view-settings', 'Configurações & Histórico'],
  };

  document.querySelectorAll('.view').forEach((v) => v.classList.remove('active'));
  const [targetId, title] = viewMap[view] || viewMap.deck;
  $(targetId).classList.add('active');
  $('viewTitle').textContent = title;

  appState.onlyFavorites = view === 'favorites';
  if (view === 'library' || view === 'favorites' || view === 'categories') {
    renderLibrary();
  } else if (view === 'devices') {
    loadDevicesAndRouting();
  } else if (view === 'obs') {
    loadObsGuide();
  } else if (view === 'decks') {
    loadDeckIntegration();
  } else if (view === 'settings') {
    loadSettingsAndHistory();
  } else if (view === 'myinstants' && $('myinstantsGrid').children.length === 0) {
    searchMyInstants('');
  }
}

// ---------------- PERFIS E GRADE ----------------
async function loadProfiles() {
  appState.profilesData = await invoke('get_profiles_snapshot');
  const activeId = appState.profilesData.active_profile_id;
  appState.activeProfile =
    appState.profilesData.profiles.find((p) => p.id === activeId) ||
    appState.profilesData.profiles[0];

  renderProfilePills();
  renderDeckGrid();
}

function renderProfilePills() {
  const container = $('profilePills');
  container.innerHTML = '';
  for (const p of appState.profilesData.profiles) {
    const btn = document.createElement('button');
    btn.className = `profile-pill ${p.id === appState.activeProfile.id ? 'active' : ''}`;
    btn.innerHTML = `${renderIcon(p.icon, 14)}<span>${p.name}</span>`;
    btn.onclick = async () => {
      appState.activeProfile = await invoke('set_active_profile', { profileId: p.id });
      appState.profilesData.active_profile_id = p.id;
      renderProfilePills();
      renderDeckGrid();
    };
    container.appendChild(btn);
  }

  const layoutVal = `${appState.activeProfile.grid_cols}x${appState.activeProfile.grid_rows}`;
  const sel = $('gridLayoutSelect');
  if ([...sel.options].some((o) => o.value === layoutVal)) {
    sel.value = layoutVal;
  }
}

function renderDeckGrid() {
  const grid = $('deckGrid');
  const prof = appState.activeProfile;
  const totalSlots = prof.grid_cols * prof.grid_rows;
  grid.style.gridTemplateColumns = `repeat(${prof.grid_cols}, minmax(0, 1fr))`;
  grid.innerHTML = '';

  const q = appState.searchQuery.trim().toLowerCase();
  const activeIds = new Set(appState.mixer?.active_button_ids || []);

  for (let slot = 0; slot < totalSlots; slot++) {
    const btnData = prof.buttons.find((b) => b.slot_index === slot);
    const pad = document.createElement('div');
    pad.dataset.slot = slot;
    pad.draggable = !!btnData;

    if (!btnData) {
      pad.className = 'pad-slot empty';
      pad.innerHTML = `<span style="font-size:22px;opacity:.55">+</span><small style="font-size:11px;margin-top:4px">Slot ${slot + 1}</small>`;
      pad.onclick = () => openButtonModal(slot, null);
    } else {
      const hiddenBySearch = q && !btnData.label.toLowerCase().includes(q);
      const isPlaying = activeIds.has(btnData.id);
      pad.className = `pad-slot filled ${isPlaying ? 'playing' : ''}`;
      pad.style.setProperty('--pad-color', btnData.color || '#00d2ff');
      if (hiddenBySearch) pad.style.opacity = '0.25';
      pad.dataset.buttonId = btnData.id;

      pad.innerHTML = `
        ${btnData.image_url ? `<img class="pad-bg-img" src="${btnData.image_url}" alt="" />` : ''}
        <div class="pad-accent-bar"></div>
        ${btnData.hotkey ? `<span class="pad-hotkey">${btnData.hotkey}</span>` : ''}
        <button class="pad-edit-btn" title="Configurar botão">${renderIcon('edit', 13)}</button>
        <div class="pad-icon">${renderIcon(btnData.icon || 'volume', 28)}</div>
        <div class="pad-label">${btnData.label}</div>
        <div class="pad-waves"><span></span><span></span><span></span></div>
      `;

      pad.querySelector('.pad-edit-btn').onclick = (e) => {
        e.stopPropagation();
        openButtonModal(slot, btnData);
      };

      pad.oncontextmenu = (e) => {
        e.preventDefault();
        openButtonModal(slot, btnData);
      };

      if (btnData.trigger_mode === 'Hold') {
        pad.onmousedown = () => triggerButton(btnData.id, true);
        pad.onmouseup = () => triggerButton(btnData.id, false);
        pad.onmouseleave = () => triggerButton(btnData.id, false);
      } else {
        pad.onclick = () => triggerButton(btnData.id, true);
      }
    }

    // Drag & Drop para reorganizar botões ou soltar som da biblioteca
    pad.ondragstart = () => {
      appState.dragSourceSlot = slot;
    };
    pad.ondragover = (e) => {
      e.preventDefault();
    };
    pad.ondrop = async (e) => {
      e.preventDefault();
      const soundId = e.dataTransfer?.getData('text/sound-id');
      if (soundId) {
        appState.activeProfile = await invoke('assign_sound_to_slot', {
          profileId: prof.id,
          soundId,
          slotIndex: slot,
        });
        renderDeckGrid();
        showToast('Som atribuído ao botão!');
        return;
      }
      if (appState.dragSourceSlot !== null && appState.dragSourceSlot !== slot) {
        appState.activeProfile = await invoke('move_button_slot', {
          profileId: prof.id,
          fromSlot: appState.dragSourceSlot,
          toSlot: slot,
        });
        appState.dragSourceSlot = null;
        renderDeckGrid();
      }
    };

    grid.appendChild(pad);
  }
}

async function triggerButton(buttonId, pressed) {
  try {
    const cmd = pressed ? 'play_button' : 'release_button';
    await invoke(cmd, { buttonId });
    await refreshMixerSnapshot();
  } catch (err) {
    showToast(String(err), true);
  }
}

// ---------------- BIBLIOTECA ----------------
async function loadLibrary() {
  appState.sounds = await invoke('list_sounds');
  appState.categories = await invoke('list_categories');
  renderLibrary();
}

function renderLibrary() {
  const chips = $('categoryChips');
  chips.innerHTML = '';
  const cats = ['Todas', ...appState.categories];
  for (const cat of cats) {
    const c = document.createElement('button');
    c.className = `chip ${appState.selectedCategory === cat ? 'active' : ''}`;
    c.textContent = cat;
    c.onclick = () => {
      appState.selectedCategory = cat;
      renderLibrary();
    };
    chips.appendChild(c);
  }

  const list = $('soundList');
  list.innerHTML = '';
  const q = appState.searchQuery.trim().toLowerCase();

  const filtered = appState.sounds.filter((s) => {
    if (appState.onlyFavorites && !s.is_favorite) return false;
    if (appState.selectedCategory !== 'Todas' && s.category !== appState.selectedCategory) {
      return false;
    }
    if (q && !s.name.toLowerCase().includes(q) && !s.category.toLowerCase().includes(q)) {
      return false;
    }
    return true;
  });

  if (filtered.length === 0) {
    list.innerHTML = `<div class="panel-card"><p class="muted">Nenhum áudio encontrado. Clique em "+ Importar Arquivos" ou arraste MP3, WAV, OGG, FLAC, M4A ou AAC para o SoundDeck.</p></div>`;
    return;
  }

  for (const s of filtered) {
    const card = document.createElement('div');
    card.className = 'sound-card';
    card.draggable = true;
    card.ondragstart = (e) => {
      e.dataTransfer.setData('text/sound-id', s.id);
    };

    card.innerHTML = `
      <div class="sound-card-top">
        <div class="sound-badge-icon" style="background:${s.color}20; border:1px solid ${s.color}55; color:${s.color}">${renderIcon(s.icon, 20)}</div>
        <div class="sound-meta">
          <strong>${s.name}</strong>
          <small>${s.category} • ${s.format} • ${formatDuration(s.duration_ms)} • ${s.source}</small>
        </div>
        <button class="btn-icon-sm" data-fav title="Favorito" style="color:${s.is_favorite ? '#fbbf24' : '#64748b'}">${renderIcon('star', 14)}</button>
      </div>
      <div class="sound-card-actions">
        <button class="btn btn-ghost btn-sm" data-preview>${renderIcon('headphones', 14)} Ouvir</button>
        <button class="btn btn-primary btn-sm" data-play>${renderIcon('play', 14)} Tocar na Live</button>
        <button class="btn btn-ghost btn-sm" data-add-pad>+ No Deck</button>
        <button class="btn btn-ghost btn-sm" data-edit>${renderIcon('edit', 14)} Editar</button>
        <button class="btn btn-danger-outline btn-sm" data-del>${renderIcon('trash', 14)}</button>
      </div>
    `;

    card.querySelector('[data-fav]').onclick = async () => {
      await invoke('update_sound', { id: s.id, isFavorite: !s.is_favorite });
      await loadLibrary();
    };
    card.querySelector('[data-preview]').onclick = () => invoke('preview_sound', { soundId: s.id });
    card.querySelector('[data-play]').onclick = () => invoke('play_sound', { soundId: s.id });
    card.querySelector('[data-add-pad]').onclick = async () => {
      appState.activeProfile = await invoke('assign_sound_to_slot', {
        profileId: appState.activeProfile.id,
        soundId: s.id,
        slotIndex: null,
      });
      renderDeckGrid();
      showToast(`"${s.name}" adicionado ao Soundboard!`);
    };
    card.querySelector('[data-edit]').onclick = () => openSoundModal(s);
    card.querySelector('[data-del]').onclick = async () => {
      await invoke('delete_sound', { id: s.id });
      await loadLibrary();
      await loadProfiles();
      showToast('Áudio removido.');
    };

    list.appendChild(card);
  }
}

// ---------------- MYINSTANTS EXPLORER ----------------
async function searchMyInstants(query) {
  const grid = $('myinstantsGrid');
  const notice = $('myinstantsNotice');
  notice.classList.add('hidden');
  grid.innerHTML = '<p class="muted">Buscando no MyInstants...</p>';

  try {
    const res = await invoke('myinstants_search', { query });
    if (res.notice) {
      notice.textContent = res.notice;
      notice.classList.remove('hidden');
    }
    grid.innerHTML = '';
    for (const item of res.items) {
      const card = document.createElement('div');
      card.className = 'mi-card';
      card.innerHTML = `
        <div class="mi-top">
          <div class="mi-dot" style="background:${item.color}"></div>
          <div class="sound-meta">
            <strong>${item.name}</strong>
            <small>${item.duration_label || 'Efeito MyInstants'}</small>
          </div>
        </div>
        <div class="row-actions">
          ${
            item.can_direct_import && item.audio_url
              ? `<button class="btn btn-ghost btn-sm" data-mi-prev>${renderIcon('headphones', 14)} Pré-ouvir</button>
                 <button class="btn btn-primary btn-sm" data-mi-add>+ ADICIONAR AO SOUNDBOARD</button>`
              : `<button class="btn btn-ghost btn-sm" data-mi-open>Abrir no Navegador</button>`
          }
        </div>
      `;

      const prevBtn = card.querySelector('[data-mi-prev]');
      if (prevBtn) {
        prevBtn.onclick = async () => {
          try {
            await invoke('myinstants_preview', { audioUrl: item.audio_url });
          } catch (err) {
            showToast(String(err), true);
          }
        };
      }
      const addBtn = card.querySelector('[data-mi-add]');
      if (addBtn) {
        addBtn.onclick = async () => {
          try {
            addBtn.disabled = true;
            addBtn.textContent = 'Importando...';
            await invoke('myinstants_import', {
              name: item.name,
              audioUrl: item.audio_url,
              color: item.color,
              autoAddButton: true,
            });
            await loadLibrary();
            await loadProfiles();
            showToast(`"${item.name}" salvo offline e adicionado ao Soundboard!`);
          } catch (err) {
            showToast(String(err), true);
          } finally {
            addBtn.disabled = false;
            addBtn.textContent = '+ ADICIONAR AO SOUNDBOARD';
          }
        };
      }
      const openBtn = card.querySelector('[data-mi-open]');
      if (openBtn) {
        openBtn.onclick = () => invoke('myinstants_open_browser', { url: item.page_url });
      }

      grid.appendChild(card);
    }
  } catch (err) {
    grid.innerHTML = '';
    notice.textContent = `${err} — Você pode abrir o site no navegador e importar o arquivo manualmente.`;
    notice.classList.remove('hidden');
  }
}

// ---------------- DISPOSITIVOS & OBS ----------------
async function loadDevicesAndRouting() {
  const [devices, routing] = await Promise.all([
    invoke('list_audio_devices'),
    invoke('get_audio_routing'),
  ]);
  appState.devices = devices;
  appState.routing = routing;

  const monSel = $('selectMonitorDevice');
  const liveSel = $('selectLiveDevice');
  monSel.innerHTML = '<option value="default">Padrão do Windows (Fones/Caixas)</option>';
  liveSel.innerHTML = '<option value="none">Desativado (Apenas Monitoramento)</option>';

  for (const d of devices) {
    const tag = d.virtual_info.is_virtual ? ` [${d.virtual_info.badge}]` : '';
    const optM = new Option(`${d.name}${d.is_default ? ' (Padrão)' : ''}${tag}`, d.name);
    const optL = new Option(`${d.name}${tag}`, d.name);
    monSel.appendChild(optM);
    liveSel.appendChild(optL);
  }

  if (routing.monitor.device_name) monSel.value = routing.monitor.device_name;
  if (routing.live.device_name) liveSel.value = routing.live.device_name;
  $('selectLatency').value = String(routing.monitor.buffer_frames || 512);

  updateRoutingBadges(routing);
}

function updateRoutingBadges(routing) {
  if (!routing) return;
  const liveActive = routing.live.active && routing.live.device_name;
  $('liveDot').classList.toggle('online', !!liveActive);
  $('liveStatusTitle').textContent = liveActive ? 'Live Conectada' : 'Saída Live';
  $('liveStatusDevice').textContent = routing.live.device_name || 'Selecione um cabo virtual';
  $('bottomDevicePill').textContent = liveActive
    ? `Live: ${routing.live.device_name}`
    : 'Live: Não selecionada';
  $('liveBadge').textContent = routing.live.is_virtual ? 'Cabo Virtual OK' : liveActive ? 'Ativo' : 'Inativo';
  $('monBadge').textContent = routing.monitor.active ? 'Ativo' : 'Inativo';
}

async function loadObsGuide() {
  await loadDevicesAndRouting();
  const steps = await invoke('get_obs_setup_steps');
  const grid = $('obsStepsGrid');
  grid.innerHTML = '';
  for (const st of steps) {
    const card = document.createElement('div');
    card.className = 'obs-step-card';
    card.innerHTML = `
      <div><span class="step-num">${st.step}</span><strong>${st.title}</strong></div>
      <p class="muted">${st.description}</p>
      <small style="color:#94a3b8">${st.detail}</small>
    `;
    grid.appendChild(card);
  }

  const r = appState.routing;
  $('obsRoutingSummary').innerHTML = `
    <small class="muted">
      <strong>Saída 1 (Fones):</strong> ${r?.monitor?.device_name || 'Padrão'} &nbsp;|&nbsp;
      <strong>Saída 2 (OBS / Virtual):</strong> ${r?.live?.device_name || 'Nenhum selecionado — vá em Dispositivos & Mixer'}
    </small>
  `;
}

// ---------------- MODAIS ----------------
function openButtonModal(slot, btnData) {
  appState.editingButtonSlot = slot;
  appState.editingButtonId = btnData?.id || null;

  const sel = $('btnEditSound');
  sel.innerHTML = '';
  for (const s of appState.sounds) {
    sel.appendChild(new Option(`${s.icon} ${s.name} (${s.category})`, s.id));
  }

  if (btnData) {
    sel.value = btnData.sound_id;
    $('btnEditLabel').value = btnData.label;
    $('btnEditIcon').value = btnData.icon;
    $('btnEditColor').value = btnData.color || '#00d2ff';
    $('btnEditHotkey').value = btnData.hotkey || '';
    $('btnEditTrigger').value = btnData.trigger_mode || 'Toggle';
    $('btnEditVolume').value = Math.round((btnData.volume ?? 1) * 100);
    $('valBtnVol').textContent = `${$('btnEditVolume').value}%`;
    $('btnEditImage').value = btnData.image_url || '';
    $('btnEditLoop').checked = !!btnData.looping;
    $('btnEditOverlap').checked = btnData.allow_overlap !== false;
    $('btnRemoveFromSlot').classList.remove('hidden');
  } else {
    const first = appState.sounds[0];
    $('btnEditLabel').value = first ? first.name : 'Novo Efeito';
    $('btnEditIcon').value = first ? first.icon : '🔊';
    $('btnEditColor').value = first ? first.color : '#00d2ff';
    $('btnEditHotkey').value = '';
    $('btnEditTrigger').value = 'Toggle';
    $('btnEditVolume').value = 100;
    $('valBtnVol').textContent = '100%';
    $('btnEditImage').value = '';
    $('btnEditLoop').checked = false;
    $('btnEditOverlap').checked = true;
    $('btnRemoveFromSlot').classList.add('hidden');
  }

  $('buttonModal').classList.remove('hidden');
}

function openSoundModal(sound) {
  appState.editingSoundId = sound.id;
  $('sndEditName').value = sound.name;
  $('sndEditDesc').value = sound.description || '';
  $('sndEditIcon').value = sound.icon;
  $('sndEditColor').value = sound.color || '#00d2ff';
  $('sndEditVolume').value = Math.round(sound.volume * 100);
  $('valSndVol').textContent = `${$('sndEditVolume').value}%`;
  $('sndEditTrimStart').value = sound.trim_start_ms || 0;
  $('sndEditTrimEnd').value = sound.trim_end_ms || sound.duration_ms;

  const catSel = $('sndEditCategory');
  catSel.innerHTML = '';
  for (const c of appState.categories) {
    catSel.appendChild(new Option(c, c));
  }
  catSel.value = sound.category;

  const wf = $('soundWaveformPreview');
  wf.innerHTML = '';
  for (const amp of sound.waveform || []) {
    const bar = document.createElement('div');
    bar.className = 'wave-bar';
    bar.style.height = `${Math.max(10, Math.round(amp * 100))}%`;
    wf.appendChild(bar);
  }

  $('soundModal').classList.remove('hidden');
}

// ---------------- STREAM DECKS & CONTROLADORES ----------------
async function loadDeckIntegration() {
  try {
    const data = await invoke('get_deck_integration_info');
    const srv = data.server;
    $('deckServerBadge').textContent = srv.running ? `Porta ${srv.port}` : 'Offline';
    $('deckLanUrl').value = srv.lan_web_deck_url || srv.web_deck_url;
    $('deckStopUrl').value = `${srv.local_api_url}/api/stop-all`;

    const list = $('detectedDecksList');
    list.innerHTML = '';
    if (!data.controllers || data.controllers.length === 0) {
      list.innerHTML = '<p class="muted">Nenhum controlador USB dedicado detectado agora. Você ainda pode usar atalhos F1–F24, API HTTP ou Web Deck sem fio.</p>';
    } else {
      for (const c of data.controllers) {
        const row = document.createElement('div');
        row.className = 'history-item';
        row.innerHTML = `<span><strong>${c.vendor}</strong> — ${c.name}</span><small class="badge badge-blue">Pronto</small>`;
        list.appendChild(row);
      }
    }

    const slotList = $('deckSlotUrls');
    slotList.innerHTML = '';
    const btns = appState.activeProfile?.buttons || [];
    if (btns.length === 0) {
      slotList.innerHTML = '<p class="muted">Adicione botões ao perfil ativo para gerar os links de disparo.</p>';
    } else {
      for (const b of btns) {
        const url = `${srv.local_api_url}/api/trigger/slot/${b.slot_index}`;
        const row = document.createElement('div');
        row.className = 'history-item';
        row.style.cursor = 'pointer';
        row.title = 'Clique para copiar URL';
        row.innerHTML = `<span>Slot ${b.slot_index + 1}: <strong>${b.label}</strong></span><small class="muted">${url}</small>`;
        row.onclick = async () => {
          await navigator.clipboard.writeText(url);
          showToast(`URL do Slot ${b.slot_index + 1} copiada!`);
        };
        slotList.appendChild(row);
      }
    }
  } catch (err) {
    showToast(String(err), true);
  }
}

// ---------------- CONFIGURAÇÕES & HISTÓRICO ----------------
async function loadSettingsAndHistory() {
  const [settings, history] = await Promise.all([
    invoke('get_settings'),
    invoke('get_history'),
  ]);
  $('chkMinimizeTray').checked = settings.minimize_to_tray;
  $('chkAutoStart').checked = settings.auto_start_windows;

  const hList = $('historyList');
  hList.innerHTML = '';
  if (history.length === 0) {
    hList.innerHTML = '<p class="muted">Nenhum som reproduzido ainda.</p>';
    return;
  }
  for (const h of history) {
    const row = document.createElement('div');
    row.className = 'history-item';
    const time = new Date(h.played_at).toLocaleTimeString('pt-BR');
    row.innerHTML = `<span class="title-with-icon">${renderIcon('volume', 14)} ${h.sound_name}</span><small class="muted">${time}</small>`;
    hList.appendChild(row);
  }
}

// ---------------- MIXER POLLING ----------------
async function refreshMixerSnapshot() {
  const snap = await invoke('get_mixer_snapshot');
  appState.mixer = snap;

  const monPct = Math.min(100, Math.round(snap.monitor_level * 120));
  const livePct = Math.min(100, Math.round(snap.live_level * 120));
  $('vuBottomMon').style.width = `${monPct}%`;
  $('vuBottomLive').style.width = `${livePct}%`;
  $('vuMonitorCard').style.width = `${monPct}%`;
  $('vuLiveCard').style.width = `${livePct}%`;
  $('vuObsMonitor').style.width = `${monPct}%`;
  $('vuObsLive').style.width = `${livePct}%`;

  $('activeVoicesCount').textContent = `${snap.active_voices} som(ns) ativo(s)`;
  $('globalPulse').classList.toggle('active', snap.active_voices > 0);
  $('nowPlayingLabel').textContent = snap.active_voices > 0 ? 'Reproduzindo na Live' : 'Pronto para a Live';

  // Atualiza estado visual dos pads no deck
  const activeSet = new Set(snap.active_button_ids);
  document.querySelectorAll('.pad-slot.filled').forEach((pad) => {
    pad.classList.toggle('playing', activeSet.has(pad.dataset.buttonId));
  });
}

function syncMixerSlidersFromSnapshot(snap) {
  $('rangeMasterVol').value = Math.round(snap.master_volume * 100);
  $('rangeBottomMaster').value = Math.round(snap.master_volume * 100);
  $('valMasterVol').textContent = `${Math.round(snap.master_volume * 100)}%`;
  $('valBottomMaster').textContent = `${Math.round(snap.master_volume * 100)}%`;

  $('rangeMonitorVol').value = Math.round(snap.monitor_volume * 100);
  $('valMonitorVol').textContent = `${Math.round(snap.monitor_volume * 100)}%`;

  $('rangeLiveVol').value = Math.round(snap.live_volume * 100);
  $('valLiveVol').textContent = `${Math.round(snap.live_volume * 100)}%`;

  $('rangeLiveGain').value = Math.round(snap.live_gain * 100);
  $('valLiveGain').textContent = `${Math.round(snap.live_gain * 100)}%`;

  $('rangeBalance').value = Math.round(snap.balance * 100);
  $('btnMuteMonitor').textContent = snap.monitor_muted ? 'Desmutar Monitor' : 'Mutar Monitor';
  $('btnMuteLive').textContent = snap.live_muted ? 'Desmutar Live' : 'Mutar Live';
}

// ---------------- EVENTOS & INICIALIZAÇÃO ----------------
function bindEvents() {
  document.querySelectorAll('.nav-item').forEach((btn) => {
    btn.onclick = () => switchView(btn.dataset.view);
  });

  document.querySelectorAll('[data-close-modal]').forEach((btn) => {
    btn.onclick = () => $(btn.dataset.closeModal).classList.add('hidden');
  });

  $('globalSearch').oninput = (e) => {
    appState.searchQuery = e.target.value;
    renderDeckGrid();
    renderLibrary();
  };

  $('gridLayoutSelect').onchange = async (e) => {
    const [cols, rows] = e.target.value.split('x').map(Number);
    appState.activeProfile = await invoke('update_grid_size', {
      profileId: appState.activeProfile.id,
      gridCols: cols,
      gridRows: rows,
    });
    renderDeckGrid();
  };

  const handleImport = async (autoAdd) => {
    try {
      const items = await invoke('pick_and_import_sounds', {
        category: appState.selectedCategory === 'Todas' ? null : appState.selectedCategory,
        autoAddButtons: autoAdd,
      });
      if (items.length > 0) {
        await loadLibrary();
        await loadProfiles();
        showToast(`${items.length} áudio(s) importado(s)!`);
      }
    } catch (err) {
      showToast(String(err), true);
    }
  };

  $('btnQuickImport').onclick = () => handleImport(true);
  $('btnImportInLibrary').onclick = () => handleImport(false);

  $('btnStopAll').onclick = async () => {
    await invoke('stop_all');
    await refreshMixerSnapshot();
  };

  $('btnSyncHotkeys').onclick = async () => {
    const res = await invoke('sync_hotkeys');
    const failed = res.filter((r) => !r.registered);
    if (failed.length > 0) {
      showToast(`Conflito em ${failed.length} atalho(s): ${failed[0].error}`, true);
    } else {
      showToast(`${res.length} atalho(s) globais sincronizados!`);
    }
  };

  $('btnAddCategory').onclick = async () => {
    const name = prompt('Nome da nova categoria:');
    if (name && name.trim()) {
      await invoke('add_category', { name: name.trim() });
      await loadLibrary();
    }
  };

  // MyInstants
  $('myinstantsForm').onsubmit = (e) => {
    e.preventDefault();
    searchMyInstants($('myinstantsQuery').value);
  };
  $('btnOpenMyInstantsSite').onclick = () => invoke('myinstants_open_browser', { url: null });

  // Dispositivos & Mixer
  $('selectMonitorDevice').onchange = async (e) => {
    try {
      await invoke('set_monitor_device', {
        deviceName: e.target.value === 'default' ? null : e.target.value,
      });
      await loadDevicesAndRouting();
      showToast('Saída de Monitoramento atualizada!');
    } catch (err) {
      showToast(String(err), true);
    }
  };
  $('selectLiveDevice').onchange = async (e) => {
    try {
      await invoke('set_live_device', {
        deviceName: e.target.value === 'none' ? null : e.target.value,
      });
      await loadDevicesAndRouting();
      showToast('Saída Virtual (Live) atualizada!');
    } catch (err) {
      showToast(String(err), true);
    }
  };
  $('selectLatency').onchange = async (e) => {
    await invoke('set_latency_frames', { frames: Number(e.target.value) });
    showToast('Latência atualizada!');
  };
  $('btnRefreshDevices').onclick = loadDevicesAndRouting;

  const updateMaster = async (val) => {
    const snap = await invoke('update_mixer', { masterVolume: val / 100 });
    syncMixerSlidersFromSnapshot(snap);
  };
  $('rangeMasterVol').oninput = (e) => updateMaster(Number(e.target.value));
  $('rangeBottomMaster').oninput = (e) => updateMaster(Number(e.target.value));

  $('rangeMonitorVol').oninput = async (e) => {
    const snap = await invoke('update_mixer', { monitorVolume: Number(e.target.value) / 100 });
    syncMixerSlidersFromSnapshot(snap);
  };
  $('rangeLiveVol').oninput = async (e) => {
    const snap = await invoke('update_mixer', { liveVolume: Number(e.target.value) / 100 });
    syncMixerSlidersFromSnapshot(snap);
  };
  $('rangeLiveGain').oninput = async (e) => {
    const snap = await invoke('update_mixer', { liveGain: Number(e.target.value) / 100 });
    syncMixerSlidersFromSnapshot(snap);
  };
  $('rangeBalance').oninput = async (e) => {
    const v = Number(e.target.value);
    $('valBalance').textContent = v === 0 ? 'Centro' : v < 0 ? `Esq ${Math.abs(v)}%` : `Dir ${v}%`;
    await invoke('update_mixer', { balance: v / 100 });
  };
  $('btnMuteMonitor').onclick = async () => {
    const snap = await invoke('update_mixer', { monitorMuted: !appState.mixer.monitor_muted });
    appState.mixer = snap;
    syncMixerSlidersFromSnapshot(snap);
  };
  $('btnMuteLive').onclick = async () => {
    const snap = await invoke('update_mixer', { liveMuted: !appState.mixer.live_muted });
    appState.mixer = snap;
    syncMixerSlidersFromSnapshot(snap);
  };

  $('btnTestMonitor').onclick = () => invoke('test_audio_output', { target: 'monitor' });
  $('btnTestLive').onclick = () => invoke('test_audio_output', { target: 'live' });
  $('btnObsTestAudio').onclick = () => invoke('test_audio_output', { target: null });
  $('btnOpenWebDeck').onclick = () => invoke('open_web_deck');
  $('btnRefreshDecks').onclick = loadDeckIntegration;

  // Botão Modal
  $('btnEditVolume').oninput = (e) => ($('valBtnVol').textContent = `${e.target.value}%`);
  $('btnSaveButton').onclick = async () => {
    try {
      const soundId = $('btnEditSound').value;
      if (!soundId) {
        showToast('Importe um áudio primeiro antes de vincular ao botão.', true);
        return;
      }
      const button = {
        id: appState.editingButtonId || crypto.randomUUID(),
        slot_index: appState.editingButtonSlot,
        sound_id: soundId,
        label: $('btnEditLabel').value.trim() || 'Efeito',
        icon: $('btnEditIcon').value.trim() || '🔊',
        color: $('btnEditColor').value,
        image_url: $('btnEditImage').value.trim() || null,
        volume: Number($('btnEditVolume').value) / 100,
        looping: $('btnEditLoop').checked,
        allow_overlap: $('btnEditOverlap').checked,
        trigger_mode: $('btnEditTrigger').value,
        hotkey: $('btnEditHotkey').value.trim() || null,
      };
      appState.activeProfile = await invoke('upsert_button', {
        profileId: appState.activeProfile.id,
        button,
      });
      $('buttonModal').classList.add('hidden');
      renderDeckGrid();
      showToast('Botão salvo!');
    } catch (err) {
      showToast(String(err), true);
    }
  };
  $('btnRemoveFromSlot').onclick = async () => {
    if (!appState.editingButtonId) return;
    appState.activeProfile = await invoke('remove_button', {
      profileId: appState.activeProfile.id,
      buttonId: appState.editingButtonId,
    });
    $('buttonModal').classList.add('hidden');
    renderDeckGrid();
  };

  // Som Modal
  $('sndEditVolume').oninput = (e) => ($('valSndVol').textContent = `${e.target.value}%`);
  $('btnPreviewEditedSound').onclick = () =>
    invoke('preview_sound', { soundId: appState.editingSoundId });
  $('btnSaveSound').onclick = async () => {
    try {
      await invoke('update_sound', {
        id: appState.editingSoundId,
        name: $('sndEditName').value.trim(),
        description: $('sndEditDesc').value.trim(),
        icon: $('sndEditIcon').value.trim() || '🔊',
        color: $('sndEditColor').value,
        category: $('sndEditCategory').value,
        volume: Number($('sndEditVolume').value) / 100,
        trimStartMs: Number($('sndEditTrimStart').value) || 0,
        trimEndMs: Number($('sndEditTrimEnd').value) || null,
      });
      $('soundModal').classList.add('hidden');
      await loadLibrary();
      showToast('Áudio atualizado!');
    } catch (err) {
      showToast(String(err), true);
    }
  };

  // Novo Perfil
  $('btnNewProfile').onclick = () => $('profileModal').classList.remove('hidden');
  $('btnCreateProfile').onclick = async () => {
    const name = $('profNewName').value.trim();
    if (!name) return;
    const [cols, rows] = $('profNewGrid').value.split('x').map(Number);
    await invoke('create_profile', {
      name,
      description: 'Perfil personalizado',
      icon: $('profNewIcon').value.trim() || '⚡',
      accentColor: $('profNewColor').value,
      gridCols: cols,
      gridRows: rows,
    });
    $('profileModal').classList.add('hidden');
    $('profNewName').value = '';
    await loadProfiles();
    showToast(`Perfil "${name}" criado!`);
  };

  // Config & Backup
  $('chkMinimizeTray').onchange = (e) =>
    invoke('update_settings', { minimizeToTray: e.target.checked });
  $('chkAutoStart').onchange = async (e) => {
    try {
      await invoke('update_settings', { autoStartWindows: e.target.checked });
      showToast('Inicialização com Windows atualizada.');
    } catch (err) {
      showToast(String(err), true);
    }
  };
  $('btnExportBackup').onclick = async () => {
    const path = await invoke('export_backup');
    if (path) showToast(`Backup salvo em ${path}`);
  };
  $('btnImportBackup').onclick = async () => {
    try {
      const res = await invoke('import_backup');
      if (res) {
        await loadProfiles();
        showToast('Perfis restaurados com sucesso!');
      }
    } catch (err) {
      showToast(String(err), true);
    }
  };
}

async function init() {
  bindEvents();
  await Promise.all([loadLibrary(), loadProfiles(), loadDevicesAndRouting()]);
  const snap = await invoke('get_mixer_snapshot');
  appState.mixer = snap;
  syncMixerSlidersFromSnapshot(snap);

  // Escuta eventos de hotkeys globais do backend
  await listen('sounddeck://hotkey-triggered', () => {
    refreshMixerSnapshot();
  });

  // Drag-and-drop nativo de arquivos do Windows Explorer (Tauri v2)
  await listen('tauri://drag-drop', async (event) => {
    const paths = event.payload?.paths || [];
    if (paths.length === 0) return;
    try {
      const items = await invoke('import_sound_files', {
        paths,
        category: null,
        autoAddButtons: true,
      });
      await loadLibrary();
      await loadProfiles();
      showToast(`${items.length} áudio(s) importado(s) para o SoundDeck!`);
    } catch (err) {
      showToast(String(err), true);
    }
  });

  setInterval(refreshMixerSnapshot, 90);
}

window.addEventListener('DOMContentLoaded', init);
