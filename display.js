// Both browser surfaces send device pixels to the same Slint input path.
function bindDisplay(image, isBusy, send, live) {
  image.draggable = false;
  let gesture = null;

  function point(event) {
    const bounds = image.getBoundingClientRect();
    return {
      x: Math.max(0, Math.min(479, Math.floor((event.clientX - bounds.left) * 480 / bounds.width))),
      y: Math.max(0, Math.min(319, Math.floor((event.clientY - bounds.top) * 320 / bounds.height))),
    };
  }

  // WASM can render every browser frame. The native HTTP bridge still
  // receives just one tap or swipe when a gesture ends.
  if (live) {
    let pending;
    let frame;
    function finish(event, phase) {
      if (!gesture || event.pointerId !== gesture.id) return;
      cancelAnimationFrame(frame);
      frame = null;
      gesture = null;
      send({ action: 'pointer', phase, ...point(event) });
    }
    image.addEventListener('pointerdown', event => {
      if (gesture || isBusy() || !event.isPrimary || event.button !== 0) return;
      gesture = { id: event.pointerId };
      image.setPointerCapture(event.pointerId);
      event.preventDefault();
      live({ action: 'pointer', phase: 'down', ...point(event) });
    });
    image.addEventListener('pointermove', event => {
      if (event.pointerId !== gesture?.id) return;
      pending = point(event);
      if (!frame) frame = requestAnimationFrame(() => {
        frame = null;
        live({ action: 'pointer', phase: 'move', ...pending });
      });
    });
    image.addEventListener('pointerup', event => finish(event, 'up'));
    for (const type of ['pointercancel', 'lostpointercapture']) {
      image.addEventListener(type, event => finish(event, 'cancel'));
    }
    image.addEventListener('wheel', event => {
      if (isBusy() || gesture || event.ctrlKey || !event.deltaY) return;
      const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? 320 : 320 / image.clientHeight;
      if (live({ action: 'pointer', phase: 'wheel', delta: -event.deltaY * unit, ...point(event) })) {
        event.preventDefault();
      }
    }, { passive: false });
    return;
  }

  image.addEventListener('pointerdown', event => {
    if (isBusy() || !event.isPrimary || event.button !== 0) return;
    gesture = { id: event.pointerId, start: point(event), moved: false };
    image.setPointerCapture(event.pointerId);
    event.preventDefault();
  });

  function moved(end) {
    return Math.hypot(end.x - gesture.start.x, end.y - gesture.start.y) > 6;
  }

  image.addEventListener('pointermove', event => {
    if (gesture && gesture.id === event.pointerId && moved(point(event))) gesture.moved = true;
  });
  image.addEventListener('pointerup', event => {
    if (!gesture || gesture.id !== event.pointerId) return;
    const end = point(event);
    const { start } = gesture;
    const swipe = moved(end);
    const tap = !gesture.moved && !swipe;
    gesture = null;
    if (tap) send({ action: 'tap', ...end });
    if (swipe) send({ action: 'swipe', ...start, end_x: end.x, end_y: end.y });
  });

  function cancel(event) {
    if (gesture && gesture.id === event.pointerId) gesture = null;
  }
  image.addEventListener('pointercancel', cancel);
  image.addEventListener('lostpointercapture', cancel);
}
