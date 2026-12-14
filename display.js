// Both browser surfaces send device pixels to the same Slint input path.
function bindDisplay(image, isBusy, send) {
  image.draggable = false;
  let gesture = null;

  function point(event) {
    const bounds = image.getBoundingClientRect();
    return {
      x: Math.max(0, Math.min(479, Math.floor((event.clientX - bounds.left) * 480 / bounds.width))),
      y: Math.max(0, Math.min(319, Math.floor((event.clientY - bounds.top) * 320 / bounds.height))),
    };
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
