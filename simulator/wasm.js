import load, { init, dispatch, pixels, set_image } from './pkg/filascan.js';

// Decode optional local catalog images once, before the first scan.
async function loadPhoto(name) {
  const photo = new Image();
  photo.src = new URL(`./images/${name}.jpg`, import.meta.url);
  await photo.decode();
  const canvas = document.createElement('canvas');
  canvas.width = photo.naturalWidth;
  canvas.height = photo.naturalHeight;
  const ctx = canvas.getContext('2d');
  ctx.drawImage(photo, 0, 0);
  const bytes = ctx.getImageData(0, 0, canvas.width, canvas.height).data;
  set_image(name, new Uint8Array(bytes.buffer), canvas.width, canvas.height);
}

export async function connect(canvas) {
  await load();
  init();
  await Promise.all(['bambu', 'prusament'].map(name =>
    loadPhoto(name).catch(error => console.warn(name, error))));
  const ctx = canvas.getContext('2d', { alpha: false });
  return payload => {
    const state = JSON.parse(dispatch(JSON.stringify(payload)));
    if (state.error) throw new Error(state.error);
    const rgba = pixels();
    const frame = new Uint8ClampedArray(rgba.buffer, rgba.byteOffset, rgba.length);
    ctx.putImageData(new ImageData(frame, canvas.width, canvas.height), 0, 0);
    return state;
  };
}

export function prepareDemo() {
  document.querySelectorAll('option.developer').forEach(option => option.remove());
  const labels = [
    ['header span', 'Interaktive Demo', 'Interactive demo'],
    ['.controls h2', 'Lesegerät ausprobieren', 'Try the reader'],
    ['label[for="tag"]', 'Spule oder Sticker auflegen', 'Place a spool or sticker'],
    ['#tag [value="none"]', 'Kein Tag', 'No tag'],
    ['#tag [value="bambu"]', 'Bambu Lab · PLA Basic Schwarz', 'Bambu Lab · PLA Basic Black'],
    ['#tag [value="ntag"]', 'NFC-Sticker', 'NFC sticker'],
    ['label[for="mode"]', 'FilaMan-Verbindung', 'FilaMan connection'],
    ['#mode [value="online"]', 'Online mit Plugin', 'Online with plugin'],
    ['#mode [value="basic"]', 'Online ohne Plugin', 'Online without plugin'],
    ['#mode [value="offline"]', 'Offline mit SD-Karte', 'Offline with SD card'],
    ['label[for="language"]', 'Sprache', 'Language'],
    ['#language [value="en"]', 'English', 'English'],
    ['#reset', 'Demo zurücksetzen', 'Reset demo'],
    ['.screen-label span', 'Virtuelles Display', 'Virtual display'],
    ['.help', 'Wähle eine Spule und tippe auf das Display. Für den Gerätestatus vom unteren Displayrand nach oben wischen. Alle Aktionen bleiben in diesem Tab.', 'Choose a spool and tap the display. Swipe up from the bottom edge for device status. All actions stay in this tab.'],
  ];
  return language => {
    document.documentElement.lang = language;
    document.title = 'FilaScan · Demo';
    document.querySelector('.controls').setAttribute('aria-label', language === 'de' ? 'Demo steuern' : 'Demo controls');
    document.querySelector('.device-panel').setAttribute('aria-label', language === 'de' ? 'Gerätedisplay' : 'Reader display');
    for (const [selector, de, en] of labels) {
      document.querySelector(selector).textContent = language === 'de' ? de : en;
    }
  };
}
