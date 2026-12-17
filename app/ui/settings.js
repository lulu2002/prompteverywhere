import { api, on, esc, toast, comboFromEvent, prettyCombo, relTime, applyTheme } from './api.js';

const $ = s => document.querySelector(s);
const nav = $('#nav'), main = $('#main');
const [catalog, platform, loaded] = await Promise.all([api.catalog(), api.platform(), api.getSettings()]);
let settings = loaded;
applyTheme(settings.ui.theme);
let capturing = false;

const SECTIONS = [
  ['general', '一般'],
  ['provider', '辨識服務'],
  ['vocab', '專有名詞'],
  ['focus', '錄音時'],
  ['output', '輸出與貼上'],
  ['look', '外觀'],
  ['history', '紀錄'],
  ['about', '關於'],
];
const LANGS = [['zh-TW', '中文（台灣）'], ['zh-HK', '中文（香港）'], ['zh-CN', '中文（中國）'], ['en', 'English'], ['ja', '日本語'], ['ko', '한국어']];
const TIER_BADGE = { recommended: '<span class="badge">推薦</span>', free_trial: '<span class="badge free">免費試用</span>', local: '<span class="badge local">離線</span>' };

/* ---------- 共用元件 */

const get = path => path.split('.').reduce((o, k) => o?.[k], settings);
function set(path, value) {
  const keys = path.split('.');
  const last = keys.pop();
  keys.reduce((o, k) => (o[k] ??= {}), settings)[last] = value;
  save();
}
let saveTimer;
function save() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(async () => { await api.saveSettings(settings); toast('已儲存'); }, 400);
}

const toggle = (path, label, hint = '') => `
  <div class="row"><div class="label"><div>${label}</div>${hint ? `<div class="mute">${hint}</div>` : ''}</div>
  <label class="switch"><input type="checkbox" data-bind="${path}" ${get(path) ? 'checked' : ''} aria-label="${esc(label.replace(/<[^>]+>/g, ''))}"><span></span></label></div>`;

const row = (label, hint, ctl) => `
  <div class="row"><div class="label"><div>${label}</div>${hint ? `<div class="mute">${hint}</div>` : ''}</div><div class="ctl">${ctl}</div></div>`;

function chips(id, values, placeholder) {
  return `<div class="chips" id="${id}">${values.map((v, i) => `<span>${esc(v)}<button data-i="${i}" aria-label="移除 ${esc(v)}">×</button></span>`).join('')}
    <input type="text" placeholder="${esc(placeholder)}" aria-label="${esc(placeholder)}"></div>`;
}

function bindChips(id, path) {
  const box = document.getElementById(id);
  if (!box) return;
  const input = box.querySelector('input');
  const add = () => {
    const items = input.value.split(/[,\n,]/).map(s => s.trim()).filter(Boolean);
    if (!items.length) return;
    set(path, [...new Set([...get(path), ...items])]);
    show(current, id);
  };
  input.addEventListener('keydown', e => {
    if (e.key === 'Enter' || e.key === ',') { e.preventDefault(); add(); }
    if (e.key === 'Backspace' && !input.value && get(path).length) { set(path, get(path).slice(0, -1)); show(current, id); }
  });
  input.addEventListener('blur', add);
  input.addEventListener('paste', () => setTimeout(add));
  box.querySelectorAll('button[data-i]').forEach(b => b.addEventListener('click', () => {
    set(path, get(path).filter((_, i) => i !== +b.dataset.i));
    show(current, id);
  }));
}

/* ---------- 各分頁 */

const views = {
  general: () => `
    <h1>一般</h1>
    <div class="group">
      ${row('快捷鍵', '按一下開始聆聽，再按一下結束', `<button id="hotkey" aria-label="變更快捷鍵">${capturing ? '按下組合鍵…' : prettyCombo(settings.hotkey, platform.os)}</button>`)}
      ${row('講的語言', '另外會自動辨識夾雜的英文', `<select data-bind="language">${LANGS.map(([v, n]) => `<option value="${v}" ${settings.language === v ? 'selected' : ''}>${n}</option>`).join('')}</select>`)}
      ${toggle('launch_at_login', '開機時自動啟動')}
    </div>
    <div class="group">
      ${toggle('newline_on_pause', '停頓時自動換行', '講完一句、停一下就換到下一行（即時字幕的服務才有）')}
      ${toggle('traditional_chinese', '轉成台灣/香港繁體用語', '有些服務會輸出簡體字，開著會自動轉換；已經是繁體就不會動')}
      ${row('沒聲音時自動結束', '忘了按停止時，避免一直把靜音送去辨識服務計費；0 = 不自動結束', `<input type="number" min="0" max="120" step="1" data-bind="idle_stop_minutes" value="${settings.idle_stop_minutes}" style="width:80px"> <span class="mute" style="align-self:center">分鐘</span>`)}
    </div>
    <p class="small mute"><a href="#" id="rerun">重新執行首次設定精靈</a></p>`,

  provider() {
    const p = catalog.find(x => x.id === settings.provider) ?? catalog[0];
    const c = settings.providers[p.id] ?? {};
    return `
    <h1>辨識服務</h1>
    <div class="provgrid" role="radiogroup" aria-label="辨識服務">${catalog.map(x => `
      <button class="prov" role="radio" data-id="${x.id}" aria-checked="${x.id === p.id}" ${x.available ? '' : 'disabled'}>
        <span class="dot"></span><span><b>${esc(x.name)}</b> ${TIER_BADGE[x.tier] ?? ''}${x.available ? '' : ' <span class="badge soon">即將推出</span>'}
        ${settings.providers[x.id]?.api_key ? ' <span class="small mute">· 已設定</span>' : ''}</span>
        <p>${esc(x.pitch)}</p></button>`).join('')}
    </div>
    <div class="group-title">${esc(p.name)} 設定</div>
    <div class="group">
      ${p.needs_base_url ? `<div class="row stack"><div>伺服器網址</div><input type="text" data-bind="providers.${p.id}.base_url" value="${esc(c.base_url)}" placeholder="http://localhost:8000/v1"></div>` : ''}
      <div class="row stack"><div>API key ${p.signup_url ? `<a href="#" id="signup" class="small">取得 key ↗</a>` : ''}</div>
        <div class="keyrow"><input type="password" id="key" data-bind="providers.${p.id}.api_key" value="${esc(c.api_key)}" autocomplete="off" spellcheck="false" placeholder="貼上 API key">
        <button id="verify">測試連線</button></div>
        <div class="status" id="status" role="status"></div></div>
      ${p.models.length ? row('模型', '', `<select data-bind="providers.${p.id}.model">
        <option value="">預設(${esc(p.default_model)})</option>
        ${p.models.map(m => `<option ${c.model === m ? 'selected' : ''}>${esc(m)}</option>`).join('')}</select>`)
        : `<div class="row stack"><div>模型</div><input type="text" data-bind="providers.${p.id}.model" value="${esc(c.model)}" placeholder="${esc(p.default_model)}"></div>`}
      ${p.supports_prompt ? `<div class="row stack"><div>情境描述 <span class="mute small">選填，描述你通常在講什麼</span></div>
        <textarea data-bind="providers.${p.id}.prompt" placeholder="例如：軟體開發、Minecraft 伺服器外掛">${esc(c.prompt)}</textarea></div>` : ''}
    </div>`;
  },

  vocab: () => `
    <h1>專有名詞</h1>
    <p class="mute" style="margin-bottom:14px">把常講的英文名稱、人名、產品名加進來，辨識會準很多。按 Enter 或逗號新增，也可以一次貼上一整串。</p>
    ${chips('kw', settings.keywords, '輸入名詞…')}
    ${(catalog.find(x => x.id === settings.provider)?.supports_keywords ?? true) ? '' : '<p class="unsupported" style="margin-top:8px">目前的辨識服務不支援專有名詞提示，換成 Soniox 或 Deepgram 才會生效。</p>'}`,

  focus: () => `
    <h1>錄音時</h1>
    <p class="mute" style="margin-bottom:14px">講話的時候暫時把會干擾的聲音關掉，結束後自動恢復。只會恢復自己動過的東西。</p>
    <div class="group">
      ${toggle('focus.pause_media', '暫停正在播放的音樂和影片', platform.features.pause_media === 'partial' ? '<span class="unsupported">macOS 只能送出播放/暫停鍵，沒在播的時候可能反而開始播</span>' : '')}
      ${toggle('focus.mute_output', '把耳機/喇叭靜音', '錄音中途才響的通知、Discord 有人講話也聽不到')}
    </div>
    ${platform.features.mute_mic_apps ? `
    <div class="group-title">把這些 app 的麥克風靜音</div>
    ${chips('apps', settings.focus.mute_mic_apps, '程式名稱，例如 discord')}
    <p class="small mute" style="margin-top:8px">對方聽不到你，但 Discord 介面上的靜音圖示不會亮。</p>`
    : '<p class="small mute">macOS 不允許靜音其他 app 的麥克風。</p>'}`,

  output: () => `
    <h1>輸出與貼上</h1>
    <div class="group">
      ${toggle('paste.auto_paste', '結束後自動貼上', '關閉時文字只會放進剪貼簿，自己按貼上')}
      ${row('貼上的按鍵', '終端機要用 Ctrl+Shift+V', `<select data-bind="paste.shortcut">
        <option value="standard" ${settings.paste.shortcut === 'standard' ? 'selected' : ''}>${platform.os === 'macos' ? '⌘V' : 'Ctrl+V'}</option>
        <option value="terminal" ${settings.paste.shortcut === 'terminal' ? 'selected' : ''}>Ctrl+Shift+V</option></select>`)}
      ${row('貼上前等待', '等焦點回到原本的視窗', `<input type="number" min="0" max="2000" step="50" data-bind="paste.delay_ms" value="${settings.paste.delay_ms}" style="width:110px"> <span class="mute" style="align-self:center">毫秒</span>`)}
    </div>
    ${platform.features.auto_paste === 'needs_setup' ? `<p class="small mute">Wayland 下自動貼上需要 ydotool。打開開關時會一步步引導你設定。</p>` : ''}`,

  look() {
    const u = settings.ui;
    const seg = (val, label) => `<button role="radio" data-theme-pick="${val}" aria-checked="${u.theme === val}">${label}</button>`;
    return `
    <h1>外觀</h1>
    <div class="group">
      ${row('主題', '套用到所有視窗', `<div class="seg" role="radiogroup" aria-label="主題">${seg('system', '跟隨系統')}${seg('light', '淺色')}${seg('dark', '深色')}</div>`)}
    </div>
    <div class="group-title">聆聽視窗</div>
    <div class="group">
      ${toggle('ui.show_live_transcript', '講話時顯示即時字幕', '關閉時只顯示聆聽狀態和音量')}
      <div class="row stack"><div>背景不透明度 <span class="mute" id="opv">${Math.round(u.opacity * 100)}%</span></div>
        <input type="range" min="0.3" max="1" step="0.01" data-bind="ui.opacity" value="${u.opacity}" aria-label="背景不透明度"></div>
      <div class="row stack"><div>字幕字級 <span class="mute" id="fsv">${u.font_size}px</span></div>
        <input type="range" min="13" max="22" step="1" data-bind="ui.font_size" value="${u.font_size}" aria-label="字幕字級"></div>
      <div class="row stack"><div class="mute small">預覽</div>
        <div class="pvwrap"><iframe id="pv" title="聆聽視窗預覽" src="${previewSrc()}"></iframe></div></div>
    </div>`;
  },

  history: () => `
    <h1>紀錄</h1>
    <div class="hist-tools"><input type="search" id="q" placeholder="搜尋紀錄" aria-label="搜尋紀錄"><button id="clear">全部清除</button></div>
    <div class="hist" id="hist"><div class="empty">載入中…</div></div>
    <div class="group" style="margin-top:18px">
      ${toggle('history.enabled', '保存紀錄')}
      ${row('最多保留', '', `<input type="number" min="10" max="10000" step="10" data-bind="history.max_entries" value="${settings.history.max_entries}" style="width:110px"> <span class="mute" style="align-self:center">筆</span>`)}
    </div>`,

  about: () => `
    <h1>關於</h1>
    <div class="group">
      ${row('版本', '', '<span class="mute">0.1.0(預覽)</span>')}
      ${row('自動更新', '有新版時在背景下載，下次啟動套用', '<button id="upd">檢查更新</button>')}
      ${row('設定資料夾', '', '<button id="cfgdir">打開</button>')}
    </div>
    <p class="small mute">PromptEverywhere · MIT License</p>`,
};

/* ---------- 外觀預覽 */

function previewSrc() {
  const u = settings.ui;
  const p = new URLSearchParams({ alpha: u.opacity, fs: u.font_size });
  if (u.theme !== 'system') p.set('theme', u.theme);
  return `popup.html?${p}`;
}
let pvTimer;
function refreshPreview() {
  clearTimeout(pvTimer);
  pvTimer = setTimeout(() => { const f = $('#pv'); if (f) f.src = previewSrc(); }, 150);
}

/* ---------- 紀錄 */

async function renderHistory() {
  const list = $('#hist');
  if (!list) return;
  const q = ($('#q')?.value ?? '').trim().toLowerCase();
  const items = (await api.history()).filter(h => !q || h.text.toLowerCase().includes(q));
  list.innerHTML = items.length ? items.map(h => `
    <div class="item"><div class="text">${esc(h.text)}</div>
      <div class="meta">${relTime(h.at_ms)} · ${esc(h.provider)} · ${(h.duration_ms / 1000).toFixed(1)} 秒</div>
      <div class="acts"><button data-copy="${h.at_ms}">複製</button><button class="ghost" data-del="${h.at_ms}" aria-label="刪除">刪除</button></div></div>`).join('')
    : `<div class="empty">${q ? '沒有符合的紀錄' : '還沒有紀錄。按快捷鍵講一句話試試看。'}</div>`;
  list.querySelectorAll('[data-copy]').forEach(b => b.addEventListener('click', async () => {
    const h = items.find(x => x.at_ms === +b.dataset.copy);
    await api.copyHistory(h.at_ms);
    try { await navigator.clipboard?.writeText(h.text); } catch {}
    toast('已複製');
  }));
  list.querySelectorAll('[data-del]').forEach(b => b.addEventListener('click', async () => { await api.deleteHistory(+b.dataset.del); renderHistory(); }));
}

/* ---------- 切換分頁與事件 */

let current = (location.hash.slice(1) && views[location.hash.slice(1)]) ? location.hash.slice(1) : 'general';

function show(id, refocus) {
  current = id;
  nav.querySelectorAll('button').forEach(b => b.dataset.s === id ? b.setAttribute('aria-current', 'page') : b.removeAttribute('aria-current'));
  main.innerHTML = `<section>${views[id]()}</section>`;
  wire();
  if (refocus) document.querySelector(`#${refocus} input`)?.focus();
}

function wire() {
  main.querySelectorAll('[data-bind]').forEach(el => el.addEventListener(el.type === 'checkbox' || el.tagName === 'SELECT' ? 'change' : 'input', () => {
    const v = el.type === 'checkbox' ? el.checked : el.type === 'number' || el.type === 'range' ? Number(el.value) : el.value;
    set(el.dataset.bind, v);
    if (el.dataset.bind === 'ui.opacity') $('#opv').textContent = `${Math.round(v * 100)}%`;
    if (el.dataset.bind === 'ui.font_size') $('#fsv').textContent = `${v}px`;
    if (el.dataset.bind.startsWith('ui.')) refreshPreview();
    if (el.dataset.bind === 'language' || el.dataset.bind.startsWith('providers.')) { const s = $('#status'); if (s) s.textContent = ''; }
  }));
  main.querySelectorAll('[data-theme-pick]').forEach(b => b.addEventListener('click', () => {
    set('ui.theme', b.dataset.themePick);
    applyTheme(settings.ui.theme);
    main.querySelectorAll('[data-theme-pick]').forEach(x => x.setAttribute('aria-checked', x === b));
    refreshPreview();
  }));
  bindChips('kw', 'keywords');
  bindChips('apps', 'focus.mute_mic_apps');
  $('#hotkey')?.addEventListener('click', () => { capturing = !capturing; show('general'); });
  $('#rerun')?.addEventListener('click', e => { e.preventDefault(); toast('下次開啟時會顯示精靈'); set('onboarding_completed', false); });
  main.querySelectorAll('.prov').forEach(b => b.addEventListener('click', () => { set('provider', b.dataset.id); show('provider'); }));
  $('#signup')?.addEventListener('click', e => { e.preventDefault(); api.openUrl(catalog.find(x => x.id === settings.provider).signup_url); });
  $('#verify')?.addEventListener('click', async () => {
    const st = $('#status');
    st.className = 'status'; st.textContent = '測試中…';
    const r = await api.verifyProvider(settings.provider, settings.providers[settings.provider] ?? {});
    st.className = `status ${r.ok ? 'ok' : 'bad'}`;
    st.textContent = r.ok ? '✓ 連線成功' : `✕ ${r.message}`;
  });
  $('#q')?.addEventListener('input', renderHistory);
  $('#clear')?.addEventListener('click', async () => { await api.clearHistory(); renderHistory(); });
  $('#upd')?.addEventListener('click', () => toast('已經是最新版'));
  renderHistory();
}

document.addEventListener('keydown', async e => {
  if (!capturing) return;
  e.preventDefault();
  if (e.key === 'Escape') { capturing = false; return show('general'); }
  const combo = comboFromEvent(e);
  if (!combo) return;
  capturing = false;
  const previous = settings.hotkey;
  settings.hotkey = combo;
  const r = await api.setHotkey(combo);
  if (!r.ok) settings.hotkey = previous;
  show('general');
  toast(r.ok ? '快捷鍵已更新' : `快捷鍵沒有設定成功:${r.message}`);
});

nav.insertAdjacentHTML('beforeend', SECTIONS.map(([id, name]) => `<button data-s="${id}">${name}</button>`).join('') + '<div class="foot">變更會自動儲存</div>');
nav.querySelectorAll('button').forEach(b => b.addEventListener('click', () => show(b.dataset.s)));
on('history_changed', renderHistory);
show(current);
