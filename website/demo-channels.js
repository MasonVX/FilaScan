// Include after the demo markup with data-channel, data-stable and optionally data-beta.
(() => {
  const { channel, stable, beta } = document.currentScript.dataset;
  const current = channel === 'beta' ? 'beta' : 'stable';
  const dev = new URLSearchParams(location.search).get('mode') === 'dev';
  const switcher = document.createElement('nav');
  switcher.className = 'demo-channels';

  const style = document.createElement('style');
  style.textContent = `
    main > header { flex-wrap:wrap; }
    .demo main > header { height:auto; min-height:56px; padding-block:6px; }
    .demo #demo-name { display:none; }
    .demo-channels { display:flex; align-items:center; gap:4px; margin-left:auto;
      font:500 12px/1.3 system-ui,sans-serif; white-space:nowrap; }
    .demo-channels a, .demo-channels .channel-current, .demo-channels .channel-only {
      display:inline-block; margin:0; padding:5px 8px; border:1px solid #425159;
      border-radius:8px; color:#acc1c5; text-decoration:none; font-size:12px; }
    .demo-channels .channel-current, .demo-channels .channel-only {
      color:#68e0c3; background:#173932; border-color:#397e70; }
    .demo-channels a:hover { color:#68e0c3; border-color:#68e0c3; }
    .demo-channels a:focus-visible { outline:2px solid #68e0c3; outline-offset:2px; }
    @media(max-width:600px) {
      .demo main > header { height:auto; min-height:48px; flex-wrap:wrap; padding:8px 4vw; }
      main > header { flex-wrap:wrap; }
    .demo main > header { height:auto; min-height:56px; padding-block:6px; }
    .demo #demo-name { display:none; }
    .demo-channels { order:1; gap:3px; }
      .demo-channels a, .demo-channels .channel-current, .demo-channels .channel-only {
        padding:4px 5px; font-size:11px; }
    }
  `;
  document.head.append(style);

  function render() {
    const de = document.documentElement.lang.toLowerCase().startsWith('de');
    switcher.setAttribute('aria-label', de ? 'Demo-Version' : 'Demo version');
    switcher.replaceChildren();
    const channels = beta ? ['stable', 'beta'] : ['stable'];
    for (const name of channels) {
      const active = name === current;
      const item = document.createElement(active ? 'span' : 'a');
      const version = name === 'stable' ? stable : beta;
      const label = name === 'stable' ? (de ? 'Stabil' : 'Stable') : 'Beta';
      item.textContent = version ? `${label} ${version}` : label;
      if (active) {
        item.className = beta ? 'channel-current' : 'channel-only';
        item.setAttribute('aria-current', 'page');
      } else {
        const path = name === 'beta' ? './beta/' : '../';
        item.href = path + (dev ? '?mode=dev' : '');
      }
      switcher.append(item);
    }
  }

  function mount() {
    const header = document.querySelector('main > header');
    if (!header) return;
    const source = header.querySelector('a');
    if (source) {
      source.href = 'https://github.com/MasonVX/spool-scanner-firmware/tree/filascan-v' +
        (current === 'stable' ? stable : beta);
      source.before(switcher);
    } else {
      header.append(switcher);
    }
  }
  render();
  mount();
  // The simulator replaces the header when its WebAssembly demo starts.
  new MutationObserver(mount).observe(document.querySelector('main'), { childList: true });
  new MutationObserver(render).observe(document.documentElement, {
    attributes: true, attributeFilter: ['lang']
  });
})();
