/** Local layout only: no native commands, storage, or file permissions. */
export function installPreviewSplitter(handle: HTMLElement, preview: HTMLElement, axis: "width" | "height" = "width"): () => void {
  const grid = handle.parentElement;
  if (!grid) return () => {};
  const vertical = axis === "height";
  const minimum = vertical ? 64 : 160;
  const property = vertical ? "--preview-height" : "--preview-width";
  const marker = vertical ? "data-preview-height-resized" : "data-preview-resized";
  const size = () => vertical ? preview.offsetHeight : preview.offsetWidth;
  const coordinate = (event: PointerEvent) => vertical ? event.clientY : event.clientX;
  let drag: { id: number; position: number; size: number; scale: number } | null = null;
  const bounds = () => {
    const css = getComputedStyle(grid);
    if (vertical) {
      const heading = Number.parseFloat(css.getPropertyValue("--preview-heading-height")) || 41;
      return Math.max(minimum, Math.floor(grid.clientHeight - heading - 96));
    }
    const gap = Number.parseFloat(css.columnGap) || 0;
    const main = Number.parseFloat(css.getPropertyValue("--split-main-min")) || 280;
    return Math.max(minimum, Math.floor(grid.clientWidth - gap - main));
  };
  const sync = () => {
    const max = bounds();
    handle.setAttribute("aria-valuemin", String(minimum));
    handle.setAttribute("aria-valuemax", String(max));
    handle.setAttribute("aria-valuenow", String(Math.max(minimum, Math.min(max, size()))));
    handle.setAttribute("aria-valuetext", size() + " Pixel Vorschau");
  };
  const setWidth = (width: number) => {
    const next = Math.max(minimum, Math.min(bounds(), Math.round(width)));
    grid.style.setProperty(property, next + "px");
    grid.setAttribute(marker, "");
    sync();
  };
  const reset = () => {
    grid.removeAttribute(marker);
    grid.style.removeProperty(property);
    sync();
  };
  const start = (event: PointerEvent) => {
    if (!event.isPrimary || event.button !== 0 || drag || !handle.getClientRects().length) return;
    const layoutSize = vertical ? grid.offsetHeight : grid.offsetWidth;
    if (layoutSize <= 0) return;
    const rect = grid.getBoundingClientRect();
    const scale = (vertical ? rect.height : rect.width) / layoutSize;
    if (!Number.isFinite(scale) || scale <= 0) return;
    try { handle.setPointerCapture(event.pointerId); } catch { return; }
    drag = { id: event.pointerId, position: coordinate(event), size: size(), scale };
    handle.dataset.dragging = "";
    handle.focus({ preventScroll: true });
    event.preventDefault();
  };
  const move = (event: PointerEvent) => {
    if (!drag || drag.id !== event.pointerId) return;
    const delta = (coordinate(event) - drag.position) / drag.scale;
    setWidth(drag.size + (vertical ? delta : -delta));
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
      case "ArrowLeft": if (vertical) return; setWidth(size() + step); break;
      case "ArrowRight": if (vertical) return; setWidth(size() - step); break;
      case "ArrowDown": if (!vertical) return; setWidth(size() + step); break;
      case "ArrowUp": if (!vertical) return; setWidth(size() - step); break;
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
