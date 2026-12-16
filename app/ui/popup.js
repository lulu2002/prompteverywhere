import { api, on, esc, isPreview, applyTheme } from './api.js';

const $ = s => document.getElementById(s);
const [settings, catalog, platform] = await Promise.all([api.getSettings(), api.catalog(), api.platform()]);
const provider = catalog.find(p => p.id === settings.provider);
const key = settings.hotkey.replace('Super', platform.os === 'windows' ? 'Win' : platform.os === 'macos' ? '⌘' : 'Meta');

// 設定視窗的即時預覽會用網址參數覆寫外觀
const q = new URLSearchParams(location.search);
function applyLook(ui) {
  applyTheme(q.get('theme') ?? ui.theme);
  document.documentElement.style.setProperty('--alpha', q.get('alpha') ?? ui.opacity);
  document.documentElement.style.setProperty('--fs', `${q.get('fs') ?? ui.font_size}px`);
}
applyLook(settings.ui);
on('settings_changed', s => applyLook(s.ui));
$('who').textContent = provider?.name ?? '';
$('hint').textContent = settings.paste.auto_paste
  ? `Enter / ${key} → 貼上 · Esc → 取消`
  : `Enter / ${key} → 複製到剪貼簿 · Esc → 取消`;
if (!settings.ui.show_live_transcript) $('text').hidden = true;
else if (provider && !provider.streaming) $('text').innerHTML = `<span class="placeholder">${esc(provider.name)} 錄完才辨識，沒有即時字幕</span>`;

on('level', v => { $('lv').style.width = `${v}%`; });
on('transcript', t => {
  if (!settings.ui.show_live_transcript) return;
  $('text').innerHTML = `${esc(t.final_text)}<span class="interim">${esc(t.interim)}</span>`;
});
function resetText() {
  const text = $('text');
  text.className = 'text';
  text.hidden = !settings.ui.show_live_transcript;
  text.innerHTML = provider && !provider.streaming
    ? `<span class="placeholder">${esc(provider.name)} 錄完才辨識，沒有即時字幕</span>` : '';
}

on('state', s => {
  if (s.kind === 'listening') resetText();
  const st = $('status');
  st.className = `status ${s.kind === 'error' ? 'err' : s.kind === 'finishing' ? 'busy' : ''}`;
  st.textContent = { listening: '● 聆聽中…', finishing: provider?.streaming ? '● 處理中…' : '● 辨識中…', error: '✕ 錯誤' }[s.kind];
  if (s.kind === 'error') { $('text').hidden = false; $('text').className = 'text err'; $('text').textContent = s.message; }
});

document.addEventListener('keydown', e => {
  if (e.key === 'Enter') api.finishDictation?.();
  if (e.key === 'Escape') api.cancelDictation?.();
});
$('frame').addEventListener('mousedown', e => {
  if (e.button === 0) globalThis.__TAURI__?.window.getCurrentWindow().startDragging();
});

// 視窗高度跟著字幕長高(Tauri 視窗不會自己縮放)
const tw = globalThis.__TAURI__;
if (tw) {
  new ResizeObserver(() => {
    const h = Math.ceil($('frame').getBoundingClientRect().height);
    tw.window.getCurrentWindow().setSize(new tw.dpi.LogicalSize(520, h)).catch(() => {});
  }).observe($('frame'));
}

// 設計稿預覽：循環播放一段假字幕
if (isPreview) {
  const run = async () => { await api.startTest(); setTimeout(run, 1800); };
  run();
}
