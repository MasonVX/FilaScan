// The artwork lives outside Slint. Only the simulated tag changes on the reader.
const waves = '<path d="M6 9q2 3 0 6m4-9q4 6 0 12m4-15q6 9 0 18M18 1q7 11 0 22"/>';
const icon = paths => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths}</svg>`;

function spool(dark) {
  const id = dark ? 'prusa' : 'bambu';
  const face = dark ? '#262d34' : '#f2f3ef';
  const edge = dark ? '#101317' : '#9fa9ae';
  const accent = dark ? '#ff7b32' : '#248d58';
  const holes = Array.from({length: 36}, (_, i) =>
    `<g transform="rotate(${i * 10})"><circle cy="-38" r="1.5"/><circle cy="-33" r="1.3"/></g>`).join('');
  return `<svg viewBox="0 0 144 116" aria-hidden="true">
    <defs>
      <linearGradient id="${id}-rim" x2="0" y2="1">
        <stop stop-color="${face}"/><stop offset=".45" stop-color="${edge}"/><stop offset="1" stop-color="${face}"/>
      </linearGradient>
      <linearGradient id="${id}-shine" x2="0" y2="1">
        <stop stop-color="#13171c"/><stop offset=".22" stop-color="#646970"/>
        <stop offset=".43" stop-color="#24282e"/><stop offset=".85" stop-color="#090b0f"/><stop offset="1" stop-color="#343c46"/>
      </linearGradient>
    </defs>
    <g transform="translate(72 58) rotate(-17) translate(-72 -50)">
      <ellipse cx="93" cy="50" rx="39" ry="49" fill="${edge}" stroke="${face}" stroke-width="2"/>
      <path d="M46 7h45a34 43 0 0 1 0 86H46Z" fill="url(#${id}-shine)"/>
      ${Array.from({length: 20}, (_,i) => `<path d="M${51+i*2} 7a34 43 0 0 1 0 86" fill="none" stroke="#abb8c4" opacity=".28" stroke-width=".7"/>`).join('')}
      <g transform="translate(53 50) scale(.79 1)">
        <circle cx="6" r="49" fill="url(#${id}-rim)"/>
        <circle r="49" fill="${face}" stroke="${edge}"/>
        <circle r="46" fill="none" stroke="${edge}" stroke-width="1.5"/>
        <g fill="${dark ? '#080b10' : '#77828a'}">${holes}</g>
        <circle r="29" fill="none" stroke="${edge}"/>
        <circle r="18" fill="${edge}"/><circle r="15" fill="#13191c"/>
        <path d="M-19 -34Q0 -46 19 -34" stroke="${accent}" stroke-width="9" fill="none"/>
        <path d="M-19 34Q0 46 19 34" stroke="${face}" stroke-width="14" fill="none"/>
        <text y="39" text-anchor="middle" fill="${dark ? '#fff' : '#20252a'}" font-size="8" font-weight="800">${dark ? 'PRUSA' : 'Bambu'}</text>
      </g>
    </g></svg>`;
}

const sticker = `<svg viewBox="0 0 144 116" aria-hidden="true">
  <g transform="rotate(13 72 58)">
    <rect x="30" y="16" width="84" height="86" rx="8" fill="#98a5af"/>
    <rect x="30" y="14" width="84" height="86" rx="8" fill="#d9e1e3"/>
    <circle cx="72" cy="58" r="36" fill="#b9c5cb"/>
    <circle cx="72" cy="56" r="36" fill="#fff"/>
    <circle cx="72" cy="56" r="32" fill="none" stroke="#d3dddf"/>
    <g transform="translate(55 32) scale(1.35)" stroke="#213e46" stroke-linecap="round" fill="none" stroke-width="2.3">${waves}</g>
    <text x="72" y="78" text-anchor="middle" font-weight="800" font-size="11" letter-spacing="2" fill="#213e46">NFC</text>
  </g></svg>`;

export function prepareDemo(send, screen, status, reset) {
  const main = document.querySelector('main');
  const mode = document.querySelector('#mode');
  const language = document.querySelector('#language');
  for (const control of [mode, language]) {
    control.querySelectorAll('.developer').forEach(item => item.remove());
  }
  main.innerHTML = `
    <header><h1>${icon('<path d="M3 9V4h5m8 0h5v5M3 15v5h5m8 0h5v-5M7 12h10"/>')}Spool Scanner</h1>
      <span id="demo-name"></span>
      <a href="https://github.com/MasonVX/spool-scanner-firmware/tree/beta" target="_blank" rel="noopener">GitHub ↗</a>
    </header>
    <section class="bench">
      <h2 id="pick"></h2>
      <div class="samples">
        <button data-tag="bambu"><span>${spool(false)}</span>Bambu Lab<small>PLA Basic</small></button>
        <button data-tag="prusament"><span>${spool(true)}</span>Prusament<small>PLA Galaxy Black</small></button>
        <button data-tag="location"><span><svg viewBox="0 0 144 116" aria-hidden="true"><rect x="26" y="12" width="92" height="92" rx="8" fill="#d9e1e3"/><path d="M72 26a22 22 0 0 0-22 22c0 17 22 35 22 35s22-18 22-35a22 22 0 0 0-22-22Z" fill="#248d58"/><circle cx="72" cy="48" r="8" fill="white"/></svg></span><b>Trockenbox 1</b><small class="location-label"></small></button>
        <button data-tag="ntag"><span>${sticker}</span><b id="sticker"></b><small id="binding"></small></button>
      </div>
      <div class="reader">
        <div class="plate"><strong>Spool Scanner</strong>
          <button id="sensor" disabled>${icon(waves)}</button>
          <span class="led">RFID</span>
        </div>
        <div class="glass"></div>
      </div>
      <div class="settings"><label><span id="connection"></span></label><label><span id="lang"></span></label></div>
      <p class="hint"></p>
    </section>`;
  const find = selector => main.querySelector(selector);
  find('.glass').append(screen);
  find('.reader').after(status);
  find('#connection').after(mode);
  find('#lang').after(language);
  find('.settings').append(reset);
  const sensor = find('#sensor');
  const samples = [...main.querySelectorAll('[data-tag]')];
  let selected = null;
  const remove = () => send({action:'tag', value:'none'});
  sensor.onclick = remove;
  for (const button of samples) {
    button.disabled = true;
    button.onclick = () => button === selected ? remove() : send({action:'tag', value:button.dataset.tag});
  }

  // Animate between actual element centers so the reader also works on phones.
  function move(button, toReader) {
    const art = button.querySelector('span');
    const from = art.getBoundingClientRect();
    const to = sensor.getBoundingClientRect();
    const dx = from.left + from.width/2 - to.left - to.width/2;
    const dy = from.top + from.height/2 - to.top - to.height/2;
    const item = toReader ? art.cloneNode(true) : sensor.querySelector('span:not(.returning)');
    if (toReader) sensor.append(item);
    const frames = [
      {transform:`translate(${dx}px,${dy}px) scale(${from.width / to.width})`},
      {transform:'none'}
    ];
    const flight = item.animate(frames, {
      direction: toReader ? 'normal' : 'reverse', easing:'cubic-bezier(.3,0,.2,1)',
      duration: matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 360
    });
    if (!toReader) {
      item.classList.add('returning');
      flight.onfinish = () => item.remove();
    }
  }

  return state => {
    const de = state.language === 'de';
    document.documentElement.lang = state.language;
    document.title = 'Spool Scanner · Demo';
    const version = document.querySelector('meta[name="firmware-version"]').content;
    find('#demo-name').textContent = (de ? 'Interaktive Demo' : 'Interactive demo') + ' · ' + version;
    find('#pick').textContent = de ? 'Spule oder Sticker auswählen' : 'Choose a spool or sticker';
    find('.location-label').textContent = de ? 'Lagerort-Tag' : 'Location tag';
    find('#sticker').textContent = de ? 'NFC-Sticker' : 'NFC sticker';
    find('#binding').textContent = state.written_location || (state.bound ? `FilaMan #${state.bound_spool_id}` :
      state.written ? (de ? 'Beschrieben' : 'Written') : 'NTAG213');
    find('#connection').textContent = de ? 'FilaMan-Verbindung' : 'FilaMan connection';
    find('#lang').textContent = de ? 'Sprache' : 'Language';
    language.options[1].textContent = 'English';
    const options = de ? ['Mit Plugin', 'Ohne Plugin', 'Offline'] : ['With plugin', 'Without plugin', 'Offline'];
    [...mode.options].forEach((opt,i) => opt.textContent = options[i]);
    reset.textContent = de ? 'Zurücksetzen' : 'Reset demo';
    find('.hint').textContent = de
      ? 'Zum Entfernen erneut antippen. Für den Gerätestatus vom unteren Displayrand nach oben wischen.'
      : 'Tap again to remove. Swipe up from the bottom of the display for device status.';
    const next = samples.find(button => button.dataset.tag === state.tag);
    if (selected !== next) {
      if (selected) move(selected, false);
      if (next) move(next, true);
      selected = next;
    }
    for (const button of samples) {
      button.disabled = state.update_installing;
      button.setAttribute('aria-pressed', button === selected);
    }
    sensor.disabled = !selected || state.update_installing;
    sensor.setAttribute('aria-label', de ? 'Vom Leser entfernen' : 'Remove from reader');
    find('.plate').classList.toggle('active', !!selected);
  };
}
