export interface ResourceSample {
  cpuPercent: number | null;
  ramBytes: number | null;
  swapBytes: number | null;
  readBytesPerSecond: number | null;
  writeBytesPerSecond: number | null;
  processCount?: number | null;
  treeCpuPercent?: number | null;
  treeRssBytes?: number | null;
  treeSwapBytes?: number | null;
  treeReadBytesPerSecond?: number | null;
  treeWriteBytesPerSecond?: number | null;
}

function formatNumber(value: number | null, suffix: string): string {
  return typeof value === "number" && Number.isFinite(value) && value >= 0
    ? value.toLocaleString("de-DE", { maximumFractionDigits: 1 }) + suffix : "–";
}

function mib(value: number | null, rate = false): string {
  return formatNumber(value === null ? null : value / 1048576, rate ? " MiB/s" : " MiB");
}

export function startResourceMonitor(
  panel: HTMLElement,
  sample: () => Promise<ResourceSample | null>,
  visible: () => Promise<boolean>,
  initialEnabled = true,
): { setEnabled(enabled: boolean): void; dispose(): void } {
  const summary = panel.querySelector<HTMLElement>("#resource-summary")!;
  const detail = panel.querySelector<HTMLElement>("#resource-detail")!;
  let timer: number | undefined;
  let running = false;
  let disposed = false;
  let enabled = initialEnabled;
  let generation = 0;
  let failures = 0;

  const clear = () => {
    summary.textContent = "CPU – · RAM –";
    detail.textContent = "Hauptprozess: Messwerte momentan nicht verfügbar.";
  };
  const cancelTimer = () => {
    if (timer !== undefined) window.clearTimeout(timer);
    timer = undefined;
  };
  const schedule = (delay = 2000) => {
    cancelTimer();
    if (!disposed && enabled && !document.hidden) timer = window.setTimeout(() => void poll(), delay);
  };
  const poll = async () => {
    timer = undefined;
    if (disposed || !enabled || document.hidden || running) return;
    running = true;
    const token = generation;
    try {
      const shown = await visible();
      if (disposed || document.hidden || token !== generation) return;
      if (!shown) { clear(); return; }
      const value = await sample();
      if (disposed || document.hidden || token !== generation) return;
      if (value === null) { clear(); return; }
      const tree = value.processCount != null && value.processCount > 0;
      summary.textContent = (tree ? "CPU " : "Haupt CPU ") + formatNumber(tree ? value.treeCpuPercent ?? null : value.cpuPercent, " %")
        + " · RAM " + mib(tree ? value.treeRssBytes ?? null : value.ramBytes);
      detail.textContent = "Hauptprozess · CPU pro logischem Kern: " + formatNumber(value.cpuPercent, " %")
        + " · RAM: " + mib(value.ramBytes) + " · SWAP: " + mib(value.swapBytes)
        + " · Lesen: " + mib(value.readBytesPerSecond, true)
        + " · Schreiben: " + mib(value.writeBytesPerSecond, true)
        + (tree ? " | Prozessbaum (" + value.processCount + " Prozesse) · CPU: " + formatNumber(value.treeCpuPercent ?? null, " %")
          + " · RSS-Summe: " + mib(value.treeRssBytes ?? null) + " (gemeinsamer Speicher kann mehrfach zählen)"
          + " · SWAP: " + mib(value.treeSwapBytes ?? null) + " · Lesen: " + mib(value.treeReadBytesPerSecond ?? null, true)
          + " · Schreiben: " + mib(value.treeWriteBytesPerSecond ?? null, true) : " | Prozessbaum nicht vollständig messbar.");
      failures = 0;
    } catch {
      if (!disposed && !document.hidden && token === generation) {
        clear();
        failures = Math.min(failures + 1, 3);
      }
    } finally {
      running = false;
      schedule(failures ? Math.min(30000, 2000 * 2 ** failures) : 2000);
    }
  };
  const visibilityChanged = () => {
    generation++;
    cancelTimer();
    if (document.hidden) clear();
    else if (!running) schedule(0);
  };
  document.addEventListener("visibilitychange", visibilityChanged);
  panel.hidden = !enabled;
  if (enabled) schedule(0);
  return {
    setEnabled(next) {
      if (disposed || next === enabled) return;
      enabled = next;
      generation++;
      cancelTimer();
      failures = 0;
      clear();
      panel.hidden = !enabled;
      if (enabled && !running) schedule(0);
    },
    dispose() {
      disposed = true;
      enabled = false;
      generation++;
      cancelTimer();
      document.removeEventListener("visibilitychange", visibilityChanged);
      clear();
      panel.hidden = true;
    },
  };
}
