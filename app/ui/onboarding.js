import { api, on, esc, comboFromEvent, prettyCombo, applyTheme } from './api.js';

const $ = s => document.querySelector(s);
const main = $('#main'), next = $('#next'), back = $('#back');

const [catalog, platform, initial] = await Promise.all([api.catalog(), api.platform(), api.getSettings()]);
const settings = initial;
applyTheme(settings.ui.theme);
const state = { step: 0, provider: null, verified: false, capturing: false, said: { final_text: '', interim: '' }, testing: false };
const STEPS = ['choose', 'connect', 'hotkey', 'try', 'done'];

const TIER = {
  recommended: { who: '願意花一點錢', badge: '<span class="badge">推薦</span>' },
  free_trial: { who: '想先免費用用看', badge: '<span class="badge free">免費試用</span>' },
  local: { who: '不想上傳聲音、完全免費', badge: '<span class="badge local">離線</span>' },
};

const info = () => catalog.find(p => p.id === state.provider);
const cfg = () => (settings.providers[state.provider] ??= { api_key: '', model: '', prompt: '', base_url: '' });

function render() {
  $('#dots').innerHTML = STEPS.slice(0, -1).map((_, i) => `<i class="${i <= state.step ? 'on' : ''}"></i>`).join('');
  back.hidden = state.step === 0 || state.step === STEPS.length - 1;
  views[STEPS[state.step]]();
  main.querySelector('h1')?.focus?.();
}

const views = {
  choose() {
    const card = p => {
      const t = TIER[p.tier];
      const soon = !p.available ? ' <span class="badge soon">即將推出</span>' : '';
      return `<button class="card" data-id="${p.id}" aria-pressed="${state.provider === p.id}" ${p.available ? '' : 'disabled'}>
        ${t ? `<span class="who">${t.who}</span>` : ''}
        <h3>${esc(p.name)} ${t?.badge ?? ''}${soon}</h3>
        <p>${esc(p.pitch)}</p>
        <span class="go" aria-hidden="true">›</span></button>`;
    };
    main.innerHTML = `
      <h1 tabindex="-1">選一個辨識方式</h1>
      <p class="lead">之後隨時可以在設定裡換。</p>
      <div class="tiers">${catalog.filter(p => TIER[p.tier]).map(card).join('')}</div>
      <details ${catalog.some(p => p.tier === 'advanced' && p.id === state.provider) ? 'open' : ''}>
        <summary>其他服務（OpenAI、Groq、自架伺服器）</summary>
        <div class="adv">${catalog.filter(p => p.tier === 'advanced').map(card).join('')}</div>
      </details>`;
    main.querySelectorAll('.card').forEach(b => b.addEventListener('click', () => {
      if (state.provider !== b.dataset.id) state.verified = false;
      state.provider = b.dataset.id;
      settings.provider = state.provider;
      go(1);
    }));
    next.textContent = '下一步';
    next.disabled = !state.provider;
  },

  connect() {
    const p = info();
    if (p.tier === 'local') return views.download();
    const c = cfg();
    main.innerHTML = `
      <h1 tabindex="-1">連上 ${esc(p.name)}</h1>
      <p class="lead">${esc(p.pitch)}</p>
      <ol class="how">
        ${p.signup_url ? `<li><div><b>開啟 ${esc(p.name)} 主控台並登入</b>
          <div style="margin-top:8px"><button id="open">開啟網頁 ↗</button></div></div></li>
        <li><div><b>建立一把 API key,複製起來</b></div></li>` : ''}
        ${p.needs_base_url ? `<li><div><b>伺服器網址</b>
          <input type="text" id="base" placeholder="http://localhost:8000/v1" value="${esc(c.base_url)}" style="margin-top:8px"></div></li>` : ''}
        <li><div><b>貼到這裡${p.needs_base_url ? '(沒有就留空)' : ''}</b>
          <div class="keyrow"><input type="password" id="key" autocomplete="off" spellcheck="false" placeholder="API key" value="${esc(c.api_key)}">
          <button id="verify">驗證</button></div>
          <div class="status" id="status" role="status"></div></div></li>
      </ol>`;
    $('#open')?.addEventListener('click', () => api.openUrl(p.signup_url));
    const key = $('#key');
    key.addEventListener('input', () => { c.api_key = key.value.trim(); state.verified = false; sync(); });
    $('#base')?.addEventListener('input', e => { c.base_url = e.target.value.trim(); state.verified = false; sync(); });
    key.addEventListener('keydown', e => e.key === 'Enter' && verify());
    $('#verify').addEventListener('click', verify);
    const sync = () => {
      $('#verify').disabled = !c.api_key && !p.needs_base_url;
      next.disabled = !state.verified;
      if (state.verified) setStatus('ok', '✓ 連線成功');
    };
    async function verify() {
      setStatus('', '驗證中…');
      $('#verify').disabled = true;
      const r = await api.verifyProvider(p.id, c);
      state.verified = r.ok;
      setStatus(r.ok ? 'ok' : 'bad', r.ok ? '✓ 連線成功' : `✕ ${r.message}`);
      sync();
      if (r.ok) next.focus();
    }
    next.textContent = '下一步';
    sync();
    if (!c.api_key) key.focus();
  },

  download() {
    const p = info();
    main.innerHTML = `
      <h1 tabindex="-1">下載${esc(p.name)}</h1>
      <p class="lead">${esc(p.pitch)}</p>
      <button class="primary" id="dl">下載（約 170MB）</button>
      <div style="margin-top:16px" hidden id="prog"><progress id="bar" max="1" value="0"></progress>
      <div class="status mute" id="status" role="status"></div></div>`;
    $('#dl').addEventListener('click', async () => {
      $('#dl').disabled = true;
      $('#prog').hidden = false;
      await api.downloadLocalModel();
    });
    on('model_progress', ({ got, total, done }) => {
      $('#bar').value = got / total;
      setStatus(done ? 'ok' : '', done ? '✓ 下載完成' : `${(got / 1e6).toFixed(0)} / ${(total / 1e6).toFixed(0)} MB`);
      if (done) { state.verified = true; next.disabled = false; }
    });
    next.disabled = !state.verified;
  },

  hotkey() {
    const wayland = platform.os === 'linux' && platform.wayland;
    main.innerHTML = `
      <h1 tabindex="-1">用哪個快捷鍵開始講話?</h1>
      <p class="lead">在任何視窗按一下開始聆聽，講完再按一下（或按 Enter）,文字就會出現在剪貼簿。</p>
      <div class="combo" id="combo" aria-live="polite">${prettyCombo(settings.hotkey, platform.os)}</div>
      <button id="change">${'換一組'}</button>
      ${wayland ? `<div class="note">按「下一步」後，${esc(platform.desktop)} 會跳出一個確認快捷鍵的視窗，按「確定」就好。</div>` : ''}
      ${platform.os === 'macos' ? '<div class="note">接下來 macOS 會詢問麥克風權限，請按「允許」。</div>' : ''}`;
    const combo = $('#combo'), change = $('#change');
    change.addEventListener('click', () => {
      state.capturing = !state.capturing;
      combo.classList.toggle('capturing', state.capturing);
      combo.innerHTML = state.capturing ? '<span class="mute">現在按下你想用的組合鍵…</span>' : prettyCombo(settings.hotkey, platform.os);
      change.textContent = state.capturing ? '取消' : '換一組';
    });
    next.textContent = '下一步';
    next.disabled = false;
  },

  try() {
    main.innerHTML = `
      <h1 tabindex="-1">試講一句看看</h1>
      <p class="lead">按 ${prettyCombo(settings.hotkey, platform.os)} 或下面的按鈕，說一句話，再按一次結束。</p>
      <button class="mic" id="mic" aria-label="開始聆聽"><svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3z"/><path d="M19 11a7 7 0 0 1-14 0M12 18v3"/></svg></button>
      <div class="said" id="said" aria-live="polite"><span class="mute">辨識結果會顯示在這裡</span></div>`;
    $('#mic').addEventListener('click', toggleTest);
    next.textContent = '完成';
    next.disabled = false;
  },

  done() {
    main.innerHTML = `
      <div class="done-art"><svg width="72" height="72" viewBox="0 0 24 24" fill="none" stroke="var(--ok)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="m7.5 12.5 3 3 6-6.5"/></svg></div>
      <h1 tabindex="-1" style="text-align:center">準備好了</h1>
      <p class="lead" style="text-align:center">隨地語音 Prompt 會待在${platform.os === 'macos' ? '選單列' : '系統匣'}。<br>
      隨時按 ${prettyCombo(settings.hotkey, platform.os)} 開始講話；點圖示可以改設定、複製最近的紀錄。</p>`;
    back.hidden = true;
    next.textContent = '關閉';
    next.disabled = false;
  },
};

function setStatus(cls, text) {
  const el = $('#status');
  if (!el) return;
  el.className = `status ${cls}`;
  el.textContent = text;
}

async function toggleTest() {
  const mic = $('#mic');
  state.testing = !state.testing;
  mic.classList.toggle('live', state.testing);
  mic.setAttribute('aria-label', state.testing ? '結束聆聽' : '開始聆聽');
  if (state.testing) {
    await api.startTest();
    if (state.testing) toggleTest();
  } else {
    await api.stopTest();
  }
}

on('transcript', t => {
  const said = $('#said');
  if (!said) return;
  said.innerHTML = `${esc(t.final_text)}<span class="interim">${esc(t.interim)}</span>`;
});
on('level', v => $('#mic')?.style.setProperty('--lv', v));

document.addEventListener('keydown', async e => {
  if (!state.capturing) return;
  e.preventDefault();
  if (e.key === 'Escape') return $('#change').click();
  const combo = comboFromEvent(e);
  if (!combo) return;
  settings.hotkey = combo;
  $('#change').click();
});

async function go(delta) {
  if (STEPS[state.step] === 'hotkey' && delta > 0) {
    const r = await api.setHotkey(settings.hotkey);
    if (!r.ok) {
      main.querySelector('.note')?.remove();
      $('#combo').insertAdjacentHTML('afterend', `<div class="note" style="color:var(--bad)">快捷鍵沒有設定成功：${esc(r.message)}。換一組試試，或到系統設定手動綁定。</div>`);
      return;
    }
  }
  if (STEPS[state.step] === 'try' && delta > 0) {
    settings.onboarding_completed = true;
    await api.saveSettings(settings);
    await api.finishOnboarding();
  }
  if (STEPS[state.step] === 'done' && delta > 0) return globalThis.__TAURI__?.window.getCurrentWindow().close();
  state.step = Math.max(0, Math.min(STEPS.length - 1, state.step + delta));
  render();
}
next.addEventListener('click', () => go(1));
back.addEventListener('click', () => go(-1));

// 舊版轉移過來、key 已經填好的使用者：直接跳到選好的服務
if (settings.provider && settings.providers[settings.provider]?.api_key) state.provider = settings.provider;
render();
