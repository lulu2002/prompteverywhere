// 前端與 Rust 後端之間唯一的介面。
// 在 Tauri 裡呼叫真正的 command;直接用瀏覽器打開（設計稿預覽）時改用下方的假資料。

const tauri = globalThis.__TAURI__;

export const isPreview = !tauri;

async function call(cmd, args = {}) {
  if (tauri) return tauri.core.invoke(cmd, args);
  return mock[cmd](args);
}

export function on(event, handler) {
  if (tauri) return tauri.event.listen(event, e => handler(e.payload));
  (listeners[event] ??= []).push(handler);
  return () => {};
}

export const api = {
  platform: () => call('platform_info'),
  catalog: () => call('catalog'),
  getSettings: () => call('get_settings'),
  saveSettings: settings => call('save_settings', { settings }),
  verifyProvider: (id, cfg) => call('verify_provider', { id, cfg }),
  setHotkey: hotkey => call('set_hotkey', { hotkey }),
  history: () => call('history_list'),
  copyHistory: atMs => call('history_copy', { atMs }),
  deleteHistory: atMs => call('history_delete', { atMs }),
  clearHistory: () => call('history_clear'),
  openUrl: url => call('open_url', { url }),
  downloadLocalModel: () => call('download_local_model'),
  startTest: () => call('start_test_dictation'),
  stopTest: () => call('stop_test_dictation'),
  finishOnboarding: () => call('finish_onboarding'),
  finishDictation: () => call('finish_dictation'),
  cancelDictation: () => call('cancel_dictation'),
};

/* ---------------------------------------------------------------- 預覽用假資料 */

const listeners = {};
const emit = (event, payload) => (listeners[event] ?? []).forEach(h => h(payload));
const wait = ms => new Promise(r => setTimeout(r, ms));

const CATALOG = [
  { id: 'soniox', name: 'Soniox', tier: 'recommended', available: true, streaming: true,
    pitch: '最準、最穩定，中英夾雜也沒問題。按用量付費，每小時約 US$0.12',
    signup_url: 'https://console.soniox.com', default_model: 'stt-rt-v5', models: ['stt-rt-v5'],
    supports_keywords: true, supports_prompt: false, needs_base_url: false },
  { id: 'deepgram', name: 'Deepgram', tier: 'free_trial', available: true, streaming: true,
    pitch: '註冊就送 US$200 試用額度，不用信用卡。中文準確度比 Soniox 差一些',
    signup_url: 'https://console.deepgram.com/signup', default_model: 'nova-3', models: ['nova-3', 'nova-2'],
    supports_keywords: true, supports_prompt: false, needs_base_url: false },
  { id: 'local_sensevoice', name: '本機模型（SenseVoice）', tier: 'local', available: false, streaming: false,
    pitch: '完全免費、離線可用。一鍵下載約 170MB，講完才出字',
    signup_url: '', default_model: 'sense-voice-small-int8', models: ['sense-voice-small-int8'],
    supports_keywords: false, supports_prompt: false, needs_base_url: false },
  { id: 'openai', name: 'OpenAI', tier: 'advanced', available: true, streaming: false,
    pitch: '錄完整段才辨識，結束後多等 1–2 秒',
    signup_url: 'https://platform.openai.com/api-keys', default_model: 'gpt-transcribe',
    models: ['gpt-transcribe', 'gpt-4o-transcribe', 'whisper-1'],
    supports_keywords: true, supports_prompt: true, needs_base_url: false },
  { id: 'groq', name: 'Groq', tier: 'advanced', available: true, streaming: false,
    pitch: 'Whisper large-v3，錄完才辨識但非常快、便宜',
    signup_url: 'https://console.groq.com/keys', default_model: 'whisper-large-v3-turbo',
    models: ['whisper-large-v3-turbo', 'whisper-large-v3'],
    supports_keywords: false, supports_prompt: true, needs_base_url: false },
  { id: 'openai_compatible', name: 'OpenAI 相容服務', tier: 'advanced', available: true, streaming: false,
    pitch: '任何提供 /audio/transcriptions 的服務（自架 Whisper 伺服器等）',
    signup_url: '', default_model: 'whisper-1', models: [],
    supports_keywords: false, supports_prompt: true, needs_base_url: true },
];

let settings = {
  provider: 'soniox', language: 'zh-TW', keywords: ['ItemsAdder', 'Nexo', 'BetterHud'],
  newline_on_pause: true, traditional_chinese: true, idle_stop_minutes: 3,
  providers: { soniox: { api_key: 'sk-preview-0000', model: '', prompt: '', base_url: '' } },
  hotkey: 'Super+H',
  focus: { pause_media: true, mute_output: true, mute_mic_apps: ['legcord', 'discord', 'vesktop'] },
  ui: { theme: 'system', opacity: 0.88, font_size: 15, show_live_transcript: true },
  paste: { auto_paste: false, shortcut: 'standard', delay_ms: 250 },
  history: { enabled: true, max_entries: 500 },
  launch_at_login: true, onboarding_completed: false,
};

const now = Date.now();
let history = [
  ['幫我把這個 function 拆成兩個，一個負責讀設定檔，一個負責驗證，然後補上單元測試', 'soniox', 9_800, 4],
  ['今天的會議改到下午三點，記得帶上週的數據', 'soniox', 5_100, 38],
  ['Please review the pull request and leave comments on the error handling part.', 'soniox', 6_300, 95],
  ['ItemsAdder 的材質包要重新打包，Nexo 那邊先不要動', 'soniox', 7_200, 60 * 5],
  ['晚餐訂七點，四個人', 'deepgram', 2_400, 60 * 26],
].map(([text, provider, duration_ms, minsAgo]) => ({ text, provider, duration_ms, at_ms: now - minsAgo * 60_000 }));

const SAMPLE = ['幫我', '幫我把這段', '幫我把這段 code', '幫我把這段 code 改成', '幫我把這段 code 改成 async 的版本'];

const mock = {
  platform_info: async () => ({ os: 'linux', desktop: 'KDE', wayland: true,
    features: { mute_mic_apps: true, pause_media: 'full', auto_paste: 'needs_setup' } }),
  catalog: async () => structuredClone(CATALOG),
  get_settings: async () => structuredClone(settings),
  save_settings: async a => { settings = structuredClone(a.settings); },
  verify_provider: async ({ cfg }) => {
    await wait(900);
    return (cfg.api_key ?? '').trim().length >= 8
      ? { ok: true, message: '連線成功' }
      : { ok: false, message: 'API key 無效：伺服器回 401' };
  },
  set_hotkey: async ({ hotkey }) => { settings.hotkey = hotkey; return { ok: true, message: '' }; },
  history_list: async () => structuredClone(history),
  history_copy: async () => {},
  history_delete: async ({ atMs }) => { history = history.filter(h => h.at_ms !== atMs); },
  history_clear: async () => { history = []; },
  open_url: async () => {},
  download_local_model: async () => {
    const total = 166_000_000;
    for (let got = 0; got <= total; got += 8_300_000) {
      emit('model_progress', { got: Math.min(got, total), total });
      await wait(90);
    }
    emit('model_progress', { got: total, total, done: true });
  },
  start_test_dictation: async () => {
    for (let i = 0; i < SAMPLE.length; i++) {
      await wait(450);
      emit('level', 30 + Math.round(Math.random() * 60));
      emit('transcript', { final_text: i === SAMPLE.length - 1 ? SAMPLE[i] : '', interim: i === SAMPLE.length - 1 ? '' : SAMPLE[i] });
    }
    emit('level', 0);
  },
  stop_test_dictation: async () => {},
  finish_onboarding: async () => { settings.onboarding_completed = true; },
  finish_dictation: async () => {},
  cancel_dictation: async () => {},
};

/* ---------------------------------------------------------------- 共用小工具 */

/** 套用使用者選的主題;'system' 就交給 prefers-color-scheme。 */
export function applyTheme(theme) {
  const root = document.documentElement;
  if (theme === 'light' || theme === 'dark') root.dataset.theme = theme;
  else delete root.dataset.theme;
}

export const esc = s => String(s ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));

export function toast(msg) {
  let el = document.querySelector('.toast');
  if (!el) { el = document.createElement('div'); el.className = 'toast'; el.setAttribute('role', 'status'); document.body.append(el); }
  el.textContent = msg;
  el.classList.add('show');
  clearTimeout(toast.t);
  toast.t = setTimeout(() => el.classList.remove('show'), msg.length > 12 ? 4000 : 1600);
}

/** 按下的組合鍵 → "Ctrl+Shift+H";只有修飾鍵時回傳 null。 */
export function comboFromEvent(e) {
  const mods = [];
  if (e.ctrlKey) mods.push('Ctrl');
  if (e.altKey) mods.push('Alt');
  if (e.shiftKey) mods.push('Shift');
  if (e.metaKey) mods.push('Super');
  if (['Control', 'Alt', 'Shift', 'Meta', 'OS'].includes(e.key)) return null;
  let key = e.code.replace(/^Key/, '').replace(/^Digit/, '');
  if (key === 'Space') key = 'Space';
  if (!mods.length && !/^F\d+$/.test(key)) return null; // 單一普通鍵會吃掉打字
  return [...mods, key].join('+');
}

/** 依平台顯示修飾鍵名稱。 */
export function prettyCombo(combo, os = 'linux') {
  const map = os === 'macos'
    ? { Super: '⌘', Ctrl: '⌃', Alt: '⌥', Shift: '⇧' }
    : { Super: os === 'windows' ? 'Win' : 'Meta' };
  return combo.split('+').map(k => `<kbd>${esc(map[k] ?? k)}</kbd>`).join(' ');
}

export function relTime(ms) {
  const m = Math.round((Date.now() - ms) / 60_000);
  if (m < 1) return '剛剛';
  if (m < 60) return `${m} 分鐘前`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h} 小時前`;
  return new Date(ms).toLocaleDateString('zh-TW', { month: 'numeric', day: 'numeric' });
}
