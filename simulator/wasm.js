import load, { init, dispatch, pixels, set_image } from './pkg/filascan.js?v=__DEMO_VERSION__';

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
  await load({ module_or_path: new URL('./pkg/filascan_bg.wasm?v=__DEMO_VERSION__', import.meta.url) });
  init();
  await Promise.all(['bambu', 'prusament'].map(name =>
    loadPhoto(name).catch(error => console.warn(name, error))));
  const ctx = canvas.getContext('2d', { alpha: false });
  let animation;
  function render(payload) {
    const state = JSON.parse(dispatch(JSON.stringify(payload)));
    if (state.error) throw new Error(state.error);
    if (state.changed) {
      const rgba = pixels();
      const frame = new Uint8ClampedArray(rgba.buffer, rgba.byteOffset, rgba.length);
      ctx.putImageData(new ImageData(frame, canvas.width, canvas.height), 0, 0);
    }
    if (state.animating && !animation) {
      animation = requestAnimationFrame(() => {
        animation = null;
        render({ action: 'snapshot' });
      });
    }
    return state;
  }
  return render;
}
