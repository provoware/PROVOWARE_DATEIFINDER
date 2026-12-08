/** Local layout only: no native commands, storage, or file permissions. */
export function installPreviewSplitter(handle: HTMLElement, preview: HTMLElement): () => void {
  const grid = handle.parentElement;
  if (!grid) return () => {};
  const minimum = 160;
  let drag: { id: number; x: number; width: number; scale: number } | null = null;
  const bounds = () => {
    const css = getComputedStyle(grid);
    const gap = Number.parseFloat(css.columnGap) || 0;
    const main = Number.parseFloat(css.getPropertyValue("--split-main-min")) || 280;
    return Math.max(minimum, Math.floor(grid.clientWidth - gap - main));
  };
  const sync = () => {
    const max = bounds();
    handle.setAttribute("aria-valuemin", String(minimum));
    handle.setAttribute("aria-valuemax", String(max));
    handle.setAttribute("aria-valuenow", String(Math.max(minimum, Math.min(max, preview.offsetWidth))));
    handle.setAttribute("aria-valuetext", preview.offsetWidth + " Pixel Vorschau");
  };
  const setWidth = (width: number) => {
    const next = Math.max(minimum, Math.min(bounds(), Math.round(width)));
    grid.style.setProperty("--preview-width", next + "px");
    grid.dataset.previewResized = "";
    sync();
  };
  const reset = () => {
    delete grid.dataset.previewResized;
    grid.style.removeProperty("--preview-width");
    sync();
  };
  const start = (event: PointerEvent) => {
    if (!event.isPrimary || event.button !== 0 || drag || !handle.getClientRects().length) return;
    if (grid.clientWidth <= 0) return;
    const scale = grid.getBoundingClientRect().width / grid.clientWidth;
    if (!Number.isFinite(scale) || scale <= 0) return;
    try { handle.setPointerCapture(event.pointerId); } catch { return; }
    drag = { id: event.pointerId, x: event.clientX, width: preview.offsetWidth, scale };
    handle.dataset.dragging = "";
    handle.focus({ preventScroll: true });
    event.preventDefault();
  };
  const move = (event: PointerEvent) => {
    if (!drag || drag.id !== event.pointerId) return;
    setWidth(drag.width + (drag.x - event.clientX) / drag.scale);
  };
  const stop = (event?: PointerEvent) => {
    if (!drag || (event && event.pointerId !== drag.id)) return;
    const id = drag.id;
    drag = null;
    delete handle.dataset.dragging;
    if (handle.hasPointerCapture(id)) handle.releasePointerCapture(id);
  };
  const key = (event: KeyboardEvent) => {
    const step = event.shiftKey ? 40 : 10;
    switch (event.key) {
      case "ArrowLeft": setWidth(preview.offsetWidth + step); break;
      case "ArrowRight": setWidth(preview.offsetWidth - step); break;
      case "Home": setWidth(bounds()); break;
      case "End": setWidth(minimum); break;
      case "Enter": reset(); break;
      default: return;
    }
    event.preventDefault();
  };
  const observer = new ResizeObserver(sync);
  observer.observe(grid);
  observer.observe(preview);
  handle.addEventListener("pointerdown", start);
  handle.addEventListener("pointermove", move);
  handle.addEventListener("pointerup", stop);
  handle.addEventListener("pointercancel", stop);
  handle.addEventListener("lostpointercapture", stop);
  handle.addEventListener("keydown", key);
  handle.addEventListener("dblclick", reset);
  sync();
  return () => {
    stop();
    observer.disconnect();
    handle.removeEventListener("pointerdown", start);
    handle.removeEventListener("pointermove", move);
    handle.removeEventListener("pointerup", stop);
    handle.removeEventListener("pointercancel", stop);
    handle.removeEventListener("lostpointercapture", stop);
    handle.removeEventListener("keydown", key);
    handle.removeEventListener("dblclick", reset);
  };
}
