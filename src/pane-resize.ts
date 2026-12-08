// Resize only inside generous desktop viewports; compact/mobile layouts stay automatic.
export interface PaneRatios { preview: number | null; search: number | null }

function ratio(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) && value > 0 && value < 1 ? value : null;
}

export function parsePaneRatios(value: unknown): PaneRatios {
  const record = value && typeof value === "object" ? value as Record<string, unknown> : {};
  return { preview: ratio(record.preview), search: ratio(record.search) };
}

export function installPaneResize(initial: unknown, save: (ratios: PaneRatios) => void): void {
  const ratios = parsePaneRatios(initial);
  const desktop = window.matchMedia("(min-width: 1200px) and (min-height: 700px)");
  const configure = (key: keyof PaneRatios, container: HTMLElement, pane: HTMLElement, grip: HTMLElement, vertical: boolean) => {
    const property = vertical ? "--search-height" : "--preview-width";
    const extent = () => vertical ? container.clientHeight : container.clientWidth;
    const size = () => vertical ? pane.offsetHeight : pane.offsetWidth;
    const limits = () => {
      const total = extent();
      const minimum = vertical ? 210 : 260;
      return [minimum, Math.max(minimum, total - (vertical ? 240 : 500))] as const;
    };
    const clamp = (pixels: number) => {
      const [min, max] = limits();
      return Math.round(Math.min(max, Math.max(min, pixels)));
    };
    const apply = () => {
      if (!desktop.matches) {
        container.style.removeProperty(property);
        return;
      }
      const value = ratios[key];
      if (value === null) container.style.removeProperty(property);
      else container.style.setProperty(property, clamp(value * extent()) + "px");
      const [min, max] = limits();
      grip.setAttribute("aria-valuemin", String(min));
      grip.setAttribute("aria-valuemax", String(Math.max(max, size())));
      grip.setAttribute("aria-valuenow", String(size()));
      grip.setAttribute("aria-valuetext", size() + " Pixel");
    };
    const update = (pixels: number) => {
      if (!desktop.matches || extent() <= 0) return;
      ratios[key] = clamp(pixels) / extent();
      apply();
    };
    const persist = () => save({ ...ratios });
    const reset = () => { ratios[key] = null; apply(); persist(); };
    let drag: { id: number; origin: number; initial: number; prior: number | null } | null = null;
    const coordinate = (event: PointerEvent) => vertical ? event.clientY : event.clientX;
    grip.addEventListener("pointerdown", (event) => {
      if (!desktop.matches || !event.isPrimary || event.button !== 0 || drag) return;
      event.preventDefault();
      grip.focus({ preventScroll: true });
      grip.setPointerCapture(event.pointerId);
      drag = { id: event.pointerId, origin: coordinate(event), initial: size(), prior: ratios[key] };
    });
    grip.addEventListener("pointermove", (event) => {
      if (!drag || drag.id !== event.pointerId) return;
      update(drag.initial + (vertical ? 1 : -1) * (coordinate(event) - drag.origin));
    });
    grip.addEventListener("pointerup", (event) => {
      if (!drag || drag.id !== event.pointerId) return;
      drag = null;
      persist();
    });
    const cancel = (event: PointerEvent) => {
      if (!drag || drag.id !== event.pointerId) return;
      ratios[key] = drag.prior;
      drag = null;
      apply();
    };
    grip.addEventListener("pointercancel", cancel);
    grip.addEventListener("lostpointercapture", cancel);
    grip.addEventListener("dblclick", reset);
    grip.addEventListener("keydown", (event) => {
      if (!desktop.matches) return;
      if (event.key === "Escape") {
        if (drag) {
          const id = drag.id;
          ratios[key] = drag.prior;
          drag = null;
          if (grip.hasPointerCapture(id)) grip.releasePointerCapture(id);
          apply();
        } else reset();
      } else if (event.key === "Home") update(limits()[0]);
      else if (event.key === "End") update(limits()[1]);
      else if (vertical && ["ArrowUp", "ArrowDown"].includes(event.key)) update(size() + (event.key === "ArrowDown" ? 16 : -16));
      else if (!vertical && ["ArrowLeft", "ArrowRight"].includes(event.key)) update(size() + (event.key === "ArrowLeft" ? 16 : -16));
      else return;
      event.preventDefault();
      if (event.key !== "Escape") persist();
    });
    const observer = new ResizeObserver(apply);
    observer.observe(container);
    desktop.addEventListener("change", apply);
    window.addEventListener("pagehide", () => {
      observer.disconnect();
      desktop.removeEventListener("change", apply);
    }, { once: true });
    apply();
  };
  configure("preview", document.querySelector<HTMLElement>(".content-grid")!, document.querySelector<HTMLElement>(".preview-panel")!, document.getElementById("preview-splitter")!, false);
  configure("search", document.querySelector<HTMLElement>(".main-column")!, document.querySelector<HTMLElement>(".search-panel")!, document.getElementById("search-splitter")!, true);
}
