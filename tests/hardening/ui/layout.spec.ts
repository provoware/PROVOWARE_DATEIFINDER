import { expect, test } from "@playwright/test";
import { formatExportLine } from "../../../src/export-lines";
import { readResultWindowPage, RESULT_WINDOW_PAGE_SIZE, type ResultWindowSource } from "../../../src/result-window-page";
import { createResultWindowState } from "../../../src/result-window-state";
import { mergeSortedResults, sortResults, type SortMode } from "../../../src/result-sort";

const themes = ["cyan", "purple", "green", "orange"] as const;

test("incremental sorting keeps result order after a folder count changes", () => {
  const entry = (displayName: string, folderPath: string, sizeBytes: number) => ({
    displayName, folderPath, sizeBytes, extension: "pdf", modifiedAt: null,
    path: `${folderPath}/${displayName}`, pathKey: `${folderPath}/${displayName}`,
  });
  const existing = [entry("datei-10.pdf", "/A", 20), entry("datei-3.pdf", "/B", 10)];
  const incoming = [entry("datei-2.pdf", "/B", 30)];
  const combined = [...existing, ...incoming];
  for (const mode of ["name-asc", "name-desc", "size-asc", "size-desc", "count-asc", "count-desc"] satisfies SortMode[]) {
    const left = sortResults(existing, mode);
    expect(mergeSortedResults(left, incoming, mode)).toEqual(sortResults(combined, mode));
  }
  expect(sortResults(combined, "name-asc").map(row => row.displayName))
    .toEqual(["datei-2.pdf", "datei-3.pdf", "datei-10.pdf"]);
  expect(mergeSortedResults(sortResults(existing, "count-desc"), incoming, "count-desc").map(row => row.folderPath))
    .toEqual(["/B", "/B", "/A"]);
  expect(existing.map(row => row.displayName)).toEqual(["datei-10.pdf", "datei-3.pdf"]);
});

test("TXT export preserves ordinary rows and escapes embedded tabs or line breaks", () => {
  expect(formatExportLine({ displayName: "bericht.txt", path: "/home/bericht.txt", sizeBytes: 42 }))
    .toBe("bericht.txt\t/home/bericht.txt\t42");
  const line = formatExportLine({
    displayName: "zeile\n2\tname.txt",
    path: "/tmp/zeile\n2\tname.txt",
    sizeBytes: 12,
  });
  expect(line).toBe("zeile\\n2\\tname.txt\t/tmp/zeile\\n2\\tname.txt\t12");
  expect(line.split("\t")).toHaveLength(3);
  expect(line).not.toMatch(/[\r\n\u0085\u2028\u2029]/u);
});

test("TXT export distinguishes literal backslashes from encoded controls", () => {
  const line = formatExportLine({
    displayName: "literal\\t und tab\t",
    path: "/tmp/literal\\n und newline\n",
    sizeBytes: 0,
  });
  expect(line).toBe("literal\\\\t und tab\\t\t/tmp/literal\\\\n und newline\\n\t0");
  expect(formatExportLine({ displayName: "a\u0085b\u2028c\u2029d\u0001e", path: "/tmp/ok", sizeBytes: 1 }))
    .toBe("a\\u0085b\\u2028c\\u2029d\\u0001e\t/tmp/ok\t1");
});

async function installSearchAdapter(
  page: import("@playwright/test").Page,
  options: { listenerFailure?: boolean; itemCount?: number; limitReached?: boolean; reportedResultCount?: number; kinds?: string[]; sizes?: number[]; modifiedTimes?: (number | null)[]; createdTimes?: (number | null)[]; ownerUids?: (number | null)[]; folders?: string[]; names?: string[]; extensions?: string[]; previewContent?: string; imageModes?: ("valid" | "broken" | "denied")[]; delayFirstImage?: boolean; delayFirstMedia?: boolean; actionDelayMs?: number; linuxTrash?: "success" | "unresolved" | "cancel" | "unsupported"; resources?: boolean; resize?: boolean; detachedWindow?: boolean } = {},
) {
  await page.addInitScript((testOptions) => {
    const {
      listenerFailure = false,
      itemCount = 1,
      kinds = [],
      sizes = [],
      modifiedTimes = [],
      createdTimes = [],
      ownerUids = [],
      folders = [],
      names = [],
      extensions = [],
      previewContent = "Beispieltext",
      imageModes = [],
      delayFirstImage = false,
      delayFirstMedia = false,
      limitReached = false,
      reportedResultCount = itemCount,
      actionDelayMs = 0,
      linuxTrash,
      resources = false,
      resize = false,
      detachedWindow = false,
    } = testOptions;
    const runtime = window as typeof window & {
      __lastSearchRequest?: unknown;
      __resourceCalls?: number;
      __resizeDirections?: string[];
      __detachedOpens?: number;
      __releaseDetachedOpen?: (fail: boolean) => void;
      __resourceVisible?: boolean;
      __previewRequests?: number;
      __imageRequests?: string[];
      __releaseImage?: () => void;
      __releaseMedia?: () => void;
      __mediaRequests?: string[];
      __lastFileActionRequest?: unknown;
      __cancelledAction?: string;
      __fileActionProgress?: (payload: { sessionId: string; completed: number; total: number; bytesCompleted: number; bytesTotal: number; bytesPerSecond: number; phase: string }) => void;
      __searchListeners?: {
        onBatch(payload: unknown): void;
        onProgress(payload: unknown): void;
        onFinished(payload: unknown): void;
      };
    };

    window.__DATEIFINDER_TEST_ADAPTER__ = {
      async getPlatformCapabilities() {
        return {
          platform: linuxTrash || resources || resize || detachedWindow ? "linux" : "browser-test",
          canPickFolder: true,
          canOpenFile: false,
          canRevealFile: false,
          canSearchRecursively: true,
          supportsPickedFiles: false,
        };
      },
      ...(detachedWindow ? {
        async openResultsWindow() {
          runtime.__detachedOpens = (runtime.__detachedOpens ?? 0) + 1;
          const fail = await new Promise<boolean>((resolve) => { runtime.__releaseDetachedOpen = resolve; });
          if (fail) throw new Error("Testfenster nicht verfügbar");
        },
      } : {}),
      ...(resize ? {
        async startResizeDragging(direction: string) {
          (runtime.__resizeDirections ??= []).push(direction);
        },
      } : {}),
      ...(resources ? {
        async processResources() {
          runtime.__resourceCalls = (runtime.__resourceCalls ?? 0) + 1;
          return { cpuPercent: 125, ramBytes: 67108864, swapBytes: 0, readBytesPerSecond: null, writeBytesPerSecond: 1048576 };
        },
        async resourceWindowVisible() { return runtime.__resourceVisible !== false; },
      } : {}),
      async pickDirectory() {
        return { path: "/test/Dokumente", pathKey: "test-root" };
      },
      async previewMedia(rootKey, pathKey) {
        if (rootKey !== "test-root") throw new Error("Suchort nicht freigegeben");
        (runtime.__mediaRequests ??= []).push(pathKey);
        const index = Number(pathKey.split("-").pop());
        if (delayFirstMedia && index === 0) {
          await new Promise<void>((resolve) => { runtime.__releaseMedia = resolve; });
        }
        // Generated with FFmpeg: 16x16, 5 fps, 1 second, black VP8 WebM, no audio.
        if (extensions[index] === "webm") {
          return Uint8Array.from(atob("GkXfo59ChoEBQveBAULygQRC84EIQoKEd2VibUKHgQJChYECGFOAZwEAAAAAAAJDEU2bdLpNu4tTq4QVSalmU6yBoU27i1OrhBZUrmtTrIHWTbuMU6uEElTDZ1OsggEjTbuMU6uEHFO7a1OsggIt7AEAAAAAAABZAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAVSalmsCrXsYMPQkBNgIxMYXZmNjEuNy4xMDNXQYxMYXZmNjEuNy4xMDNEiYhAj0AAAAAAABZUrmvIrgEAAAAAAAA/14EBc8WIIUOw5xFm/oycgQAitZyDdW5kiIEAhoVWX1ZQOIOBASPjg4QL68IA4JCwgRC6gRCagQJVsIRVuYEBElTDZ/tzc59jwIBnyJlFo4dFTkNPREVSRIeMTGF2ZjYxLjcuMTAzc3PWY8CLY8WIIUOw5xFm/oxnyKFFo4dFTkNPREVSRIeUTGF2YzYxLjE5LjEwMSBsaWJ2cHhnyKFFo4hEVVJBVElPTkSHkzAwOjAwOjAxLjAwMDAwMDAwMAAfQ7Z1QITngQCjo4EAAIAQAgCdASoQABAAAEcIhYWIhYSIAgIADA1gAP7/q1CAo5WBAMgAsQEABRCsABgAGFgv9AAIAACjlYEBkACxAQAFEKwAGAAYWC/0AAgAAKOVgQJYALEBAAUQrAAYABhYL/QACAAAo5WBAyAAsQEABRCsABgAGFgv9AAIAAAcU7trkbuPs4EAt4r3gQHxggGj8IED"), ch => ch.charCodeAt(0)).buffer;
        }
        // 1 second of silence, 8 kHz, unsigned 8-bit PCM WAV.
        const bytes = new Uint8Array(8044);
        const view = new DataView(bytes.buffer);
        bytes.set(new TextEncoder().encode("RIFF"), 0);
        view.setUint32(4, bytes.length - 8, true);
        bytes.set(new TextEncoder().encode("WAVEfmt "), 8);
        view.setUint32(16, 16, true);
        view.setUint16(20, 1, true);
        view.setUint16(22, 1, true);
        view.setUint32(24, 8000, true);
        view.setUint32(28, 8000, true);
        view.setUint16(32, 1, true);
        view.setUint16(34, 8, true);
        bytes.set(new TextEncoder().encode("data"), 36);
        view.setUint32(40, 8000, true);
        bytes.fill(128, 44);
        return bytes.buffer;
      },
      async previewText() {
        runtime.__previewRequests = (runtime.__previewRequests ?? 0) + 1;
        return previewContent;
      },
      async previewImage(rootKey, pathKey) {
        if (rootKey !== "test-root") throw new Error("Suchort nicht freigegeben");
        (runtime.__imageRequests ??= []).push(pathKey);
        const index = Number(pathKey.split("-").pop());
        if (delayFirstImage && index === 0) {
          await new Promise<void>((resolve) => { runtime.__releaseImage = resolve; });
        }
        const mode = imageModes[index] ?? "valid";
        if (mode === "denied") throw new Error("Datei nicht verfügbar");
        if (mode === "broken") return Uint8Array.of(1, 2, 3).buffer;
        // Real PNG/JPEG bytes produced by the browser encoder, no external fixtures.
        const canvas = document.createElement("canvas");
        canvas.width = index + 2;
        canvas.height = 3;
        const ctx = canvas.getContext("2d")!;
        ctx.fillStyle = "#3498db";
        ctx.fillRect(0, 0, canvas.width, canvas.height);
        const mime = extensions[index] === "jpg" ? "image/jpeg" : "image/png";
        const blob = await new Promise<Blob>((resolve, reject) =>
          canvas.toBlob((value) => value ? resolve(value) : reject(new Error("Fixture encoding failed")), mime));
        return blob.arrayBuffer();
      },
      async listenSearchEvents(listeners) {
        if (listenerFailure) throw new Error("listener registration failed");
        runtime.__searchListeners = listeners;
        return [];
      },
      async startSearch(request) {
        runtime.__lastSearchRequest = request;
        const items = Array.from({ length: itemCount }, (_, index) => ({
          id: `invoice-${index}`,
          displayName: names[index] ?? (index === 0 ? "rechnung-2025.pdf" : `rechnung-2025-${index}.pdf`),
          path: index === 0
            ? "/test/Dokumente/rechnung-2025.pdf"
            : `/test/Dokumente/rechnung-2025-${index}.pdf`,
          pathKey: `invoice-key-${index}`,
          fileIdentity: `identity-${index}`,
          extension: extensions[index] ?? "pdf",
          sizeBytes: sizes[index] ?? 2048 + index,
          modifiedAt: modifiedTimes[index] === undefined ? 1_735_689_600_000 + index : modifiedTimes[index],
          createdAt: createdTimes[index] ?? null,
          ownerUid: ownerUids[index] ?? null,
          folderPath: folders[index] ?? "/test/Dokumente",
          folderKey: folders[index] ?? "/test/Dokumente",
          kind: kinds[index] ?? "document",
        }));
        runtime.__searchListeners?.onBatch({
          sessionId: request.sessionId,
          scannedCount: itemCount,
          items,
        });
        runtime.__searchListeners?.onProgress({ sessionId: request.sessionId, scannedCount: itemCount });
        await new Promise((resolve) => setTimeout(resolve, 500));
        runtime.__searchListeners?.onFinished({
          sessionId: request.sessionId,
          scannedCount: itemCount,
          resultCount: reportedResultCount,
          skippedCount: 0,
          durationMs: 4,
          limitReached,
        });
      },
      async cancelSearch() {},
      async listenFileActionProgress(callback) {
        runtime.__fileActionProgress = callback;
        return () => {};
      },
      async executeFileAction(request) {
        runtime.__lastFileActionRequest = request;
        if (request.action === "trash") {
          if (linuxTrash === "cancel") return null;
          if (linuxTrash === "unsupported") throw new Error("Systempapierkorb nicht verfügbar");
          return { completed: 1, destination: "Systempapierkorb", recoveryAvailable: linuxTrash === "success" };
        }
        const phase = request.action === "zip" ? "ZIP: Dateien vorbereitet"
          : request.action === "move" ? "Datei wird verschoben" : "Datei wird kopiert";
        runtime.__fileActionProgress?.({ sessionId: request.sessionId, completed: 0, total: request.pathKeys.length, bytesCompleted: 512, bytesTotal: 2048, bytesPerSecond: 1024, phase });
        if (actionDelayMs) await new Promise((resolve) => setTimeout(resolve, actionDelayMs));
        if (runtime.__cancelledAction === request.sessionId) throw new Error("Dateiaktion wurde abgebrochen.");
        runtime.__fileActionProgress?.({ sessionId: request.sessionId, completed: request.pathKeys.length, total: request.pathKeys.length, bytesCompleted: 2048, bytesTotal: 2048, bytesPerSecond: 2048, phase: request.action === "zip" ? "ZIP: Archiv wird geprüft" : "Dateien geprüft" });
        return { completed: request.pathKeys.length, destination: "/test/Ziel" };
      },
      async cancelFileAction(sessionId) { runtime.__cancelledAction = sessionId; },
    };
  }, options);
}

test("result names stay readable without changing virtual row height", async ({ page }) => {
  await installSearchAdapter(page, { itemCount: 80 });
  await page.goto("/");
  await page.locator("#choose-source-nav").click();
  await page.locator("#query-input").fill("rechnung");
  await page.locator("#search-button").click();
  await expect(page.locator("#status-title")).toHaveText("80 Dateien gefunden");

  const firstRow = page.locator(".result-row").first();
  const name = firstRow.locator(".file-name");
  for (const [width, height, fontSize, rowHeight] of [
    [640, 480, "12px", "50px"],
    [768, 512, "12px", "40px"],
    [800, 600, "12px", "40px"],
    [1366, 768, "13px", "52px"],
  ] as const) {
    await page.setViewportSize({ width, height });
    await expect(name).toHaveCSS("font-size", fontSize);
    await expect(firstRow).toHaveCSS("height", rowHeight);
  }
  for (const theme of themes) {
    await page.locator("#theme-select").selectOption(theme);
    await expect(name).toHaveCSS("font-size", "13px");
  }
  await firstRow.focus();
  await expect(firstRow).toBeFocused();
  await page.locator("#results-list").evaluate(list => { list.scrollTop = list.scrollHeight; });
  await expect(page.getByText("rechnung-2025-79.pdf", { exact: true })).toBeVisible();
});

test("interactive search uses the injected platform contract and handles events", async ({ page }) => {
  await installSearchAdapter(page);
  await page.goto("/");

  await page.locator("#choose-source-nav").click();
  await expect(page.locator("#source-label")).toHaveText("Dokumente");
  await page.locator("#query-input").fill("rechnung 2025");
  await page.locator("#search-button").click();

  await expect(page.locator("#status-progress")).toBeVisible();
  await expect(page.locator("#status-detail")).toHaveText("1 geprüft · 1 Treffer");
  await expect(page.locator(".result-row")).toHaveCount(1);
  await expect(page.locator(".result-row")).toContainText("rechnung-2025.pdf");
  await expect(page.locator("#status-title")).toHaveText("1 Datei gefunden");
  await expect(page.locator("#status-detail")).toContainText("4 ms");
  await expect(page.locator("#status-progress")).toBeHidden();
  await expect(page.locator("#status-announcer")).toHaveText("1 Datei gefunden. 1 geprüft · 4 ms");
  await expect(page.locator("#cancel-search")).toBeDisabled();
});

test("result dates show the Unix epoch and reject invalid timestamps without crashing", async ({ page }) => {
  const pageErrors: string[] = [];
  page.on("pageerror", (error) => pageErrors.push(error.message));
  await installSearchAdapter(page, {
    itemCount: 4,
    names: ["a-epoch.txt", "b-invalid.txt", "c-missing.txt", "d-ordinary.txt"],
    modifiedTimes: [0, 9e15, null, Date.UTC(2026, 9, 28)],
  });
  await page.goto("/");
  await page.locator("#choose-source-nav").click();
  await page.locator("#query-input").fill("test");
  await page.locator("#search-button").click();
  await expect(page.locator("#status-title")).toHaveText("4 Dateien gefunden");
  const expectedDates = await page.evaluate(() => [
    new Intl.DateTimeFormat("de-DE").format(new Date(0)),
    "–",
    "–",
    new Intl.DateTimeFormat("de-DE").format(new Date(Date.UTC(2026, 9, 28))),
  ]);
  await expect(page.locator(".file-date")).toHaveText(expectedDates);
  expect(pageErrors).toEqual([]);
});

test("result selection keeps keyboard focus and exposes a concise selection summary", async ({ page }) => {
  await installSearchAdapter(page);
  await page.goto("/");
  await page.locator("#choose-source-nav").click();
  await page.locator("#query-input").fill("rechnung");
  await page.locator("#search-button").click();

  const row = page.locator(".result-row").first();
  await expect(row).toBeVisible();
  await row.focus();
  await row.press("Space");

  await expect(row).toBeFocused();
  await expect(row).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator("#selection-summary")).toHaveText("1 Datei ausgewählt.");
  await expect(page.locator(".row-check")).toHaveAttribute("aria-hidden", "true");
  await expect(page.locator(".file-icon")).toHaveAttribute("aria-hidden", "true");
});

for (const action of ["copy", "move", "zip"] as const) {
  test(`${action} offers a safe target-dialog workflow with lossless path keys`, async ({ page }) => {
    await installSearchAdapter(page);
    await page.goto("/");
    await expect(page.locator("#file-action-toolbar")).toBeHidden();
    await page.locator("#choose-source-nav").click();
    await page.locator("#query-input").fill("rechnung");
    await page.locator("#search-button").click();
    await expect(page.locator("#status-title")).toHaveText("1 Datei gefunden");
    await page.locator(".result-row .row-check").click();
    await expect(page.locator("#file-action-toolbar")).toBeVisible();
    await page.locator(`#action-${action}`).click();
    await expect(page.locator("#file-action-dialog")).toBeVisible();
    await page.locator("#file-action-create-folder").check();
    await page.locator("#file-action-folder-name").fill("Archiv 2026");
    if (action === "zip") {
      await page.locator("#file-action-archive-name").fill("auswahl.zip");
    }
    await page.locator("#file-action-start").click();
    await expect(page.locator("#file-action-feedback")).toContainText("erfolgreich geprüft und gespeichert");
    const request = await page.evaluate(() => (window as typeof window & {
      __lastFileActionRequest?: Record<string, unknown>;
    }).__lastFileActionRequest);
    expect(request).toMatchObject({
      action,
      rootPathKey: "test-root",
      pathKeys: ["invoice-key-0"],
      newFolderName: "Archiv 2026",
      archiveName: action === "zip" ? "auswahl.zip" : null,
    });
    await expect(page.locator("#file-action-cancel")).toHaveText("Schließen");
    if (action === "move") await expect(page.locator(".result-row")).toHaveCount(0);
  });
}

test("in-progress file operation can be cancelled without closing the safety dialog", async ({ page }) => {
  await installSearchAdapter(page, { actionDelayMs: 500 });
  await page.goto("/");
  await page.locator("#choose-source-nav").click();
  await page.locator("#query-input").fill("rechnung");
  await page.locator("#search-button").click();
  await expect(page.locator("#status-title")).toHaveText("1 Datei gefunden");
  await page.locator(".result-row .row-check").click();
  await page.locator("#action-copy").click();
  await page.locator("#file-action-start").click();
  await expect(page.locator("#file-action-cancel")).toHaveText("■ Abbrechen");
  await expect(page.locator("#file-action-progress")).toHaveAttribute("aria-valuenow", "25");
  await expect(page.locator("#file-action-byte-detail")).toContainText("512 B von 2 KB");
  await expect(page.locator("#file-action-byte-detail")).toContainText("Ø 1 KB/s");
  await page.locator("#file-action-cancel").click();
  await expect(page.locator("#file-action-dialog")).toBeVisible();
  await expect(page.locator("#file-action-feedback")).toContainText("abgebrochen");
  const cancelledId = await page.evaluate(() => (window as typeof window & { __cancelledAction?: string }).__cancelledAction);
  expect(cancelledId).toMatch(/[0-9a-f-]{36}/);
});

test("large result sets render only the visible virtual window", async ({ page }) => {
  await installSearchAdapter(page, { itemCount: 5_000 });
  await page.goto("/");
  await page.locator("#choose-source-nav").click();
  await page.locator("#query-input").fill("rechnung");
  await page.locator("#search-button").click();

  await expect(page.locator("#result-count")).toContainText("5000");
  await expect(page.locator(".results-virtual-canvas")).toBeVisible();
  expect(await page.locator(".result-row").count()).toBeLessThan(40);

  await page.locator("#results-list").evaluate((node) => {
    node.scrollTop = node.scrollHeight;
  });
  await expect.poll(async () => page.locator(".result-row").count()).toBeLessThan(40);
  await expect(page.locator(".result-row").last()).toHaveAttribute("aria-label", /Treffer 5000 von 5000$/);
  await expect(page.locator("#metric-scanned")).toHaveText("5.000");
  await expect(page.locator("#metric-found")).toHaveText("5.000");
  const dimensions = await page.locator("#results-list").evaluate((node) => ({
    viewport: node.clientHeight,
    total: node.scrollHeight,
  }));
  expect(dimensions.viewport).toBeGreaterThan(0);
  expect(dimensions.total).toBeGreaterThan(dimensions.viewport);
});

test("file kinds have subtle distinct row colors in all four themes", async ({ page }) => {
  await installSearchAdapter(page, { itemCount: 4, kinds: ["image", "document", "audio", "text"] });
  await page.goto("/");
  await page.locator("#choose-source-nav").click();
  await page.locator("#query-input").fill("rechnung");
  await page.locator("#search-button").click();
  await expect(page.locator(".result-row")).toHaveCount(4);

  for (const theme of themes) {
    await page.locator("#theme-select").selectOption(theme);
    const values = await page.locator(".result-row").evaluateAll((rows) => rows.map((row) => ({
      kind: (row as HTMLElement).dataset.kind,
      tint: getComputedStyle(row).getPropertyValue("--file-kind-rgb").trim(),
      background: getComputedStyle(row).backgroundImage,
    })));
    expect(new Set(values.map((value) => value.kind))).toEqual(new Set(["image", "document", "audio", "text"]));
    expect(new Set(values.map((value) => value.tint)).size).toBe(4);
    expect(values.every((value) => value.background.includes("linear-gradient"))).toBe(true);
  }
});

test("large-screen finding graphic shows live colored counts for type, year and size", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await installSearchAdapter(page, {
    itemCount: 6,
    kinds: ["image", "image", "document", "audio", "text", "document"],
    sizes: [0, 250, 1024 * 1024, 3 * 1024 * 1024, 50 * 1024 * 1024, 1024 * 1024 * 1024],
    modifiedTimes: [Date.UTC(2026, 1, 1), Date.UTC(2026, 1, 1), Date.UTC(2025, 1, 1), null, Date.UTC(2024, 1, 1), Date.UTC(2025, 1, 1)],
  });
  await page.goto("/");
  await expect(page.locator("#insights-toggle")).toBeHidden();
  await page.locator("#settings-button").click();
  await expect(page.locator("#settings-live-statistics")).not.toBeChecked();
  await page.locator("#settings-live-statistics").check();
  await page.keyboard.press("Escape");
  await page.locator("#choose-source-nav").click();
  await page.locator("#query-input").fill("rechnung");
  await page.locator("#search-button").click();

  await expect(page.locator("#insights-panel")).toBeVisible();
  await expect(page.locator("#insights-toggle")).toHaveAttribute("aria-expanded", "true");
  await expect(page.locator("#insights-total")).toContainText("Zwischenstand: 6");
  await expect(page.locator("#status-title")).toHaveText("6 Dateien gefunden");
  await expect(page.locator("#insights-total")).toContainText("Angezeigt: 6");
  await expect(page.locator("#insights-legend li")).toHaveCount(4);
  await expect(page.locator("#insights-legend")).toContainText("Bilder 2");
  await expect(page.locator("#insights-legend")).toContainText("Dokumente 2");
  await expect(page.locator("#insights-legend")).toContainText("Audio 1");
  await expect(page.locator("#insights-legend")).toContainText("Sonstige 1");
  const colors = await page.locator(".insights-chart-segment").evaluateAll((nodes) => nodes.map((node) => getComputedStyle(node).backgroundColor));
  expect(new Set(colors).size).toBe(4);

  await page.locator("#insights-mode").selectOption("year");
  await expect(page.locator("#insights-legend")).toContainText("2026 2");
  await expect(page.locator("#insights-legend")).toContainText("2025 2");
  await expect(page.locator("#insights-legend")).toContainText("2024 1");
  await expect(page.locator("#insights-legend")).toContainText("Ohne Datum 1");

  await page.locator("#insights-mode").selectOption("size");
  await expect(page.locator("#insights-legend")).toContainText("0 Byte 1");
  await expect(page.locator("#insights-legend")).toContainText("Unter 1 MB 1");
  await expect(page.locator("#insights-legend")).toContainText("1–10 MB 2");
  await expect(page.locator("#insights-legend")).toContainText("10–100 MB 1");
  await expect(page.locator("#insights-legend")).toContainText("Ab 1 GB 1");
  const chartDescription = await page.locator("#insights-chart").getAttribute("aria-label");
  expect(chartDescription).toContain("6 angezeigte Treffer");
});

test("optional text-content search is explicit and preview renders harmless text", async ({ page }) => {
  await installSearchAdapter(page, { itemCount: 1, kinds: ["text"], names: ["gedanken.txt"], extensions: ["txt"], previewContent: "Hallo aus der Textdatei\n<script>harmlos</script>" });
  await page.goto("/");
  await page.locator("#settings-button").click();
  await page.locator("#settings-content-search").check();
  await page.keyboard.press("Escape");
  await page.locator("#choose-source-nav").click();
  await page.locator("#query-input").fill("hallo");
  await page.locator("#search-button").click();
  await expect.poll(() => page.evaluate(() => (window as typeof window & { __lastSearchRequest?: { searchContents: boolean } }).__lastSearchRequest?.searchContents)).toBe(true);
  await page.locator(".result-row").click();
  await expect(page.locator("#text-preview")).toBeVisible();
  await expect(page.locator("#text-preview")).toContainText("Hallo aus der Textdatei");
  await expect(page.locator("#text-preview")).toContainText("<script>harmlos</script>");
  await expect(page.locator("#preview-visual")).toBeHidden();
  expect(await page.locator("#text-preview script").count()).toBe(0);
});

test("compact finding graphic is optional and never changes list scroll height", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await installSearchAdapter(page, { itemCount: 500 });
  await page.goto("/");
  await page.locator("#settings-button").click();
  await expect(page.locator("#settings-live-statistics")).not.toBeChecked();
  await page.locator("#settings-live-statistics").check();
  await page.keyboard.press("Escape");
  await page.setViewportSize({ width: 620, height: 420 });
  await page.locator("#mobile-source-button").click();
  await page.locator("#query-input").fill("rechnung");
  await page.locator("#search-button").click();
  await expect(page.locator("#insights-toggle")).toBeVisible();
  await expect(page.locator("#insights-panel")).toBeHidden();
  const before = await page.locator("#results-list").evaluate((node) => node.clientHeight);
  await page.locator("#insights-toggle").click();
  await expect(page.locator("#insights-panel")).toBeVisible();
  const after = await page.locator("#results-list").evaluate((node) => node.clientHeight);
  expect(after).toBe(before);
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(0);
  await page.locator("#insights-mode").selectOption("year");
  await expect(page.locator("#insights-legend")).toContainText("2025");
  await page.locator("#insights-toggle").click();
  await expect(page.locator("#insights-panel")).toBeHidden();
  expect(await page.locator("#results-list").evaluate((node) => node.clientHeight)).toBe(before);
});

test("empty state reflects the chosen folder and offers a helpful next action", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await installSearchAdapter(page, { itemCount: 0 });
  await page.goto("/");
  await expect(page.locator("#empty-title")).toHaveText("Noch kein Suchort gewählt.");
  await page.locator("#empty-action").click();
  await expect(page.locator("#source-label")).toHaveText("Dokumente");
  await expect(page.locator("#empty-title")).toHaveText("Suchort bereit: Dokumente");
  await page.locator("#empty-action").click();
  await expect(page.locator("#query-input")).toBeFocused();
  await page.locator("#query-input").fill("ein-nicht-vorhandener-begriff");
  await page.locator("#search-button").click();
  await expect(page.locator("#status-title")).toHaveText("0 Dateien gefunden");
  await expect(page.locator("#empty-title")).toHaveText("Keine passenden Dateien gefunden.");
  await expect(page.locator("#empty-detail")).toContainText("Dateitypfilter");
});

test("changing the folder resets stale results and visual preview details", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await installSearchAdapter(page, { kinds: ["image"] });
  await page.goto("/");
  await page.locator("#choose-source-nav").click();
  await page.locator("#query-input").fill("rechnung");
  await page.locator("#search-button").click();
  await expect(page.locator(".result-row")).toHaveCount(1);
  await page.locator(".result-row").click();
  await expect(page.locator("#preview-visual")).toHaveAttribute("data-kind", "image");
  await expect(page.locator("#preview-visual")).toHaveAttribute("data-caption", "Bilder");
  await expect(page.locator("#preview-summary")).toContainText("Bilder");
  await expect(page.locator("#status-title")).toHaveText("1 Datei gefunden");
  await page.locator("#choose-source-nav").click();
  await expect(page.locator(".result-row")).toHaveCount(0);
  await expect(page.locator("#empty-title")).toContainText("Suchort bereit");
  await expect(page.locator("#preview-visual")).toHaveAttribute("data-kind", "empty");
});

test("large desktop layouts scale navigation, typography and preview without overflowing", async ({ page }) => {
  for (const viewport of [{ width: 1440, height: 900 }, { width: 1920, height: 1080 }]) {
    await page.setViewportSize(viewport);
    await page.goto("/");
    for (const theme of themes) {
      await page.locator("#theme-select").selectOption(theme);
      const geometry = await page.evaluate(() => {
        const sidebar = document.querySelector<HTMLElement>(".sidebar")!;
        const preview = document.querySelector<HTMLElement>(".preview-panel")!;
        const title = document.querySelector<HTMLElement>(".topbar h1")!;
        const search = document.querySelector<HTMLElement>("#query-input")!;
        const emptyButton = document.querySelector<HTMLElement>("#empty-action")!;
        return {
          overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
          sidebar: sidebar.getBoundingClientRect().width,
          preview: preview.getBoundingClientRect().width,
          titleFont: Number.parseFloat(getComputedStyle(title).fontSize),
          searchFont: Number.parseFloat(getComputedStyle(search).fontSize),
          emptyButtonVisible: emptyButton.getBoundingClientRect().width > 0,
        };
      });
      expect(geometry.overflow, `${viewport.width}px, ${theme}`).toBeLessThanOrEqual(0);
      expect(geometry.sidebar).toBeGreaterThanOrEqual(185);
      expect(geometry.preview).toBeGreaterThanOrEqual(315);
      expect(geometry.titleFont).toBeGreaterThanOrEqual(27);
      expect(geometry.searchFont).toBeGreaterThanOrEqual(14);
      expect(geometry.emptyButtonVisible).toBe(true);
    }
  }
});

test("file types and any-word matching are forwarded before the scan", async ({ page }) => {
  await installSearchAdapter(page);
  await page.goto("/");
  await page.locator("#choose-source-nav").click();
  await page.locator("#query-input").fill("urlaub 2025 fotos");
  await page.locator('[data-file-type="image"]').click();
  await page.locator('[data-file-type="audio"]').click();
  await page.locator("#match-mode-select").selectOption("any");
  await page.locator("#search-button").click();

  const request = await page.evaluate(() => (window as typeof window & { __lastSearchRequest?: unknown }).__lastSearchRequest);
  expect(request).toMatchObject({
    query: "urlaub 2025 fotos",
    matchMode: "any",
    fileTypes: ["image", "audio"],
    maxResults: 20_000,
  });
  await expect(page.locator("#metric-filter")).toHaveText("Bilder, Audio");
});

test("sidebar buttons expose text labels without decorative icon characters", async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 768 });
  await page.goto("/");
  const navigation = page.getByRole("complementary", { name: "Hauptnavigation" });
  await expect(navigation.getByRole("button", { name: "Suche Dateien finden", exact: true })).toBeVisible();
  await expect(navigation.getByRole("button", { name: "Favoriten folgt in V0.2", exact: true })).toBeDisabled();
  const settings = navigation.getByRole("button", { name: "Einstellungen Anzeige & Suche", exact: true });
  await settings.focus();
  await expect(settings).toBeFocused();
  await settings.press("Enter");
  await expect(page.locator("#settings-dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(settings).toBeFocused();
  await page.setViewportSize({ width: 640, height: 480 });
  await expect(navigation).toBeHidden();
  await expect(page.getByRole("button", { name: "Einstellungen öffnen", exact: true })).toBeVisible();
});

test("header settings open and search preferences can be adjusted", async ({ page }) => {
  await page.goto("/");
  await page.locator("#settings-button").click();
  await expect(page.locator("#settings-dialog")).toBeVisible();
  await expect(page.locator("#settings-zoom")).toHaveValue("1");
  await page.locator("#settings-match-select").selectOption("any");
  await expect(page.locator("#match-mode-select")).toHaveValue("any");
  await page.locator("#settings-theme-select").selectOption("green");
  await expect(page.locator("body")).toHaveAttribute("data-theme", "green");
  await page.keyboard.press("Escape");
  await expect(page.locator("#settings-dialog")).toBeHidden();
  await expect(page.locator("#settings-button")).toBeFocused();
});

test("a smaller window scrolls results internally without horizontal growth", async ({ page }) => {
  await page.setViewportSize({ width: 620, height: 420 });
  await installSearchAdapter(page, { itemCount: 5_000 });
  await page.goto("/");
  await page.locator("#mobile-source-button").click();
  await page.locator("#query-input").fill("rechnung");
  await page.locator("#search-button").click();
  await expect(page.locator("#result-count")).toContainText("5000");

  const size = await page.evaluate(() => {
    const list = document.querySelector<HTMLElement>("#results-list")!;
    const panel = document.querySelector<HTMLElement>(".results-panel")!;
    return {
      horizontalOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
      panelHeight: panel.getBoundingClientRect().height,
      listHeight: list.clientHeight,
      scrollHeight: list.scrollHeight,
    };
  });
  expect(size.horizontalOverflow).toBeLessThanOrEqual(0);
  expect(size.panelHeight).toBeLessThanOrEqual(500);
  expect(size.scrollHeight).toBeGreaterThan(size.listHeight);
});

test("result limit is clearly reported as incomplete", async ({ page }) => {
  await installSearchAdapter(page, { itemCount: 10, limitReached: true, reportedResultCount: 20_000 });
  await page.goto("/");
  await page.locator("#choose-source-nav").click();
  await page.locator("#query-input").fill("rechnung");
  await page.locator("#search-button").click();

  await expect(page.locator("#result-limit-notice")).toBeVisible();
  await expect(page.locator("#result-limit-notice")).toContainText("Weitere passende Dateien können vorhanden sein");
  await expect(page.locator("#result-limit-notice")).toContainText("Export sind unvollständig");
  await expect(page.locator("#status-title")).toHaveText("Treffergrenze erreicht");
  await expect(page.locator(".status-block")).toHaveAttribute("data-tone", "warning");
  await expect(page.locator("#export-results")).toHaveAttribute("title", /unvollständig/);
});

test("listener failure reports an error without disabling DOM interactions", async ({ page }) => {
  await installSearchAdapter(page, { listenerFailure: true });
  await page.goto("/");

  await expect(page.locator("#status-title")).toHaveText("Suchereignisse nicht verfügbar");
  await page.locator('[data-query-chip="rechnung"]').click();
  await expect(page.locator("#query-input")).toHaveValue("rechnung");
  await page.locator("#search-help-button").click();
  await expect(page.locator("#search-help-dialog")).toBeVisible();
  await page.keyboard.press("Escape");

  await page.locator("#choose-source-nav").click();
  await page.locator("#search-button").click();
  await expect(page.locator("#status-title")).toHaveText("Suche nicht verfügbar");
  await expect(page.locator(".status-block")).toHaveAttribute("data-tone", "error");
  await expect(page.locator("#status-progress")).toBeHidden();
  await expect(page.locator("#cancel-search")).toBeDisabled();
});

test("reference shell stays inside 768x512", async ({ page }) => {
  await page.goto("/");
  const shell = page.locator(".app-shell");
  await expect(shell).toBeVisible();
  const box = await shell.boundingBox();
  expect(box).not.toBeNull();
  expect(box!.x).toBeGreaterThanOrEqual(0);
  expect(box!.y).toBeGreaterThanOrEqual(0);
  expect(box!.x + box!.width).toBeLessThanOrEqual(768);
  expect(box!.y + box!.height).toBeLessThanOrEqual(512);
});

test("brand stays inside the sidebar without colliding with the workspace", async ({ page }) => {
  await page.goto("/");
  const brand = page.locator(".brand");
  const sidebar = page.locator(".sidebar");
  const workspace = page.locator(".workspace");

  const [brandBox, sidebarBox, workspaceBox] = await Promise.all([
    brand.boundingBox(),
    sidebar.boundingBox(),
    workspace.boundingBox(),
  ]);
  expect(brandBox).not.toBeNull();
  expect(sidebarBox).not.toBeNull();
  expect(workspaceBox).not.toBeNull();
  expect(brandBox!.x + brandBox!.width).toBeLessThanOrEqual(sidebarBox!.x + sidebarBox!.width);
  expect(sidebarBox!.x + sidebarBox!.width).toBeLessThanOrEqual(workspaceBox!.x);

  const brandTitle = page.locator(".brand strong");
  const titleBox = await brandTitle.boundingBox();
  expect(titleBox).not.toBeNull();
  expect(titleBox!.x + titleBox!.width).toBeLessThanOrEqual(sidebarBox!.x + sidebarBox!.width);
  expect(await brandTitle.evaluate((node) => {
    const style = getComputedStyle(node);
    return { overflow: style.overflow, textOverflow: style.textOverflow };
  })).toEqual({ overflow: "hidden", textOverflow: "ellipsis" });
});

for (const theme of themes) {
  test(`theme ${theme} keeps identical shell geometry`, async ({ page }) => {
    await page.goto("/");
    await page.locator("body").evaluate((body, value) => {
      body.setAttribute("data-theme", String(value));
    }, theme);
    const shell = page.locator(".app-shell");
    const box = await shell.boundingBox();
    expect(box).not.toBeNull();
    expect(Math.round(box!.width)).toBe(768);
    expect(Math.round(box!.height)).toBe(512);
    const accent = await page.locator("body").evaluate((body) => getComputedStyle(body).getPropertyValue("--accent").trim());
    expect(accent.length).toBeGreaterThan(0);
  });
}

test("200-percent zoom equivalent keeps critical controls reachable", async ({ page }) => {
  // A 768x512 native window at 200% browser/WebView zoom exposes roughly a
  // 384x256 logical CSS viewport. Modelling that viewport exercises the same
  // responsive breakpoints without the artificial 100vw expansion caused by
  // CSS `zoom`.
  await page.setViewportSize({ width: 384, height: 256 });
  await page.goto("/");

  const horizontalOverflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(horizontalOverflow).toBeLessThanOrEqual(0);

  for (const selector of ["#query-input", "#search-button", "#theme-select", ".actionbar"]) {
    const control = page.locator(selector);
    await control.scrollIntoViewIfNeeded();
    const box = await control.boundingBox();
    expect(box, `${selector} missing`).not.toBeNull();
    expect(box!.x).toBeGreaterThanOrEqual(0);
    expect(box!.y).toBeGreaterThanOrEqual(0);
    expect(box!.x + box!.width).toBeLessThanOrEqual(384);
    expect(box!.y + box!.height).toBeLessThanOrEqual(256);
  }
});

test("keyboard focus targets remain present and labelled", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("#query-input")).toHaveAttribute("aria-label", "Dateinamen suchen");
  await expect(page.locator("#query-input")).toHaveAttribute("aria-describedby", "query-help");
  await expect(page.locator("#sort-select")).toHaveAttribute("aria-label", "Sortierung");
  await expect(page.locator("#theme-select")).toHaveAttribute("aria-label", "Farbschema");
  await expect(page.locator("#cancel-search")).toHaveAttribute("aria-label", "Suche abbrechen");
  await expect(page.locator("#window-close")).toHaveAttribute("aria-label", "Fenster schließen");
  await expect(page.locator(".status-block")).not.toHaveAttribute("role", "status");
  await expect(page.locator("#status-announcer")).toHaveAttribute("role", "status");
  await expect(page.locator("#status-announcer")).toHaveAttribute("aria-live", "polite");
  await expect(page.locator("#status-progress")).toHaveAttribute("role", "progressbar");
  await expect(page.locator("#status-progress")).toHaveAttribute("aria-label", "Suchfortschritt");
  await expect(page.locator("#result-count")).not.toHaveAttribute("aria-live", "polite");
  await expect(page.locator("#results-list")).toHaveAttribute("role", "group");
  await expect(page.locator("#results-list")).toHaveAttribute("aria-busy", "false");
  await expect(page.locator("#selection-summary")).toHaveAttribute("aria-live", "polite");
});

test("hidden empty state does not override native hidden semantics", async ({ page }) => {
  await page.goto("/");
  const emptyState = page.locator("#empty-state");
  await emptyState.evaluate((node) => node.setAttribute("hidden", ""));
  await expect(emptyState).toBeHidden();
});

test("search help explains the existing matcher in plain language", async ({ page }) => {
  await page.goto("/");
  const helpButton = page.locator("#search-help-button");
  const dialog = page.locator("#search-help-dialog");
  await helpButton.focus();
  await dialog.evaluate((node: HTMLDialogElement) => node.showModal());
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText("In drei Schritten");
  await expect(dialog).toContainText("mindestens einem");
  await expect(dialog).toContainText("Groß- und Kleinschreibung spielen keine Rolle");
  await expect(dialog.locator(".help-close")).toBeFocused();

  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(helpButton).toBeFocused();
});

test("non-text selection clears cached text preview and reloads on return", async ({ page }) => {
  await installSearchAdapter(page, {
    itemCount: 2,
    kinds: ["text", "image"],
    names: ["a-notiz.txt", "z-bild.png"],
    extensions: ["txt", "png"],
  });
  await page.goto("/");
  await page.locator("#choose-source-nav").click();
  await page.locator("#query-input").fill("notiz");
  await page.locator("#search-button").click();
  await expect(page.locator("#status-title")).toHaveText("2 Dateien gefunden");

  const rows = page.locator(".result-row");
  await expect(rows).toHaveCount(2);
  await rows.nth(0).click();
  await expect(page.locator("#text-preview")).toContainText("Beispieltext");
  const previewRequests = () => page.evaluate(() =>
    (window as typeof window & { __previewRequests?: number }).__previewRequests ?? 0);
  await expect.poll(previewRequests).toBe(1);

  await rows.nth(1).click();
  await expect(page.locator("#text-preview")).toBeHidden();
  await expect(page.locator("#text-preview")).toBeEmpty();

  await rows.nth(0).click();
  await expect.poll(previewRequests).toBe(2);
  await expect(page.locator("#text-preview")).toContainText("Beispieltext");
});

async function searchImageFixtures(page: import("@playwright/test").Page) {
  await page.goto("/");
  await page.locator("#choose-source-nav").click();
  await page.locator("#query-input").fill("bild");
  await page.locator("#search-button").click();
  await expect(page.locator("#status-title")).toContainText(/Datei.* gefunden/);
}

test("PNG and JPEG previews decode real raster bytes and clear on folder change", async ({ page }) => {
  await installSearchAdapter(page, {
    itemCount: 2, names: ["a-bild.png", "b-bild.jpg"],
    kinds: ["image", "image"], extensions: ["png", "jpg"],
  });
  await searchImageFixtures(page);
  const image = page.locator("#image-preview");
  await page.locator(".result-row").nth(0).click();
  await expect(image).toBeVisible();
  await expect.poll(() => image.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(2);
  const firstUrl = await image.getAttribute("src");
  expect(firstUrl).toMatch(/^blob:/);
  await page.locator(".result-row").nth(1).click();
  await expect(image).toBeVisible();
  await expect.poll(() => image.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(3);
  expect(await image.getAttribute("src")).not.toBe(firstUrl);
  const oldUrlRevoked = await page.evaluate(async (url) => {
    const probe = new Image();
    probe.src = url!;
    try { await probe.decode(); return false; } catch { return true; }
  }, firstUrl);
  expect(oldUrlRevoked).toBe(true);
  await page.locator("#choose-source-nav").click();
  await expect(image).toBeHidden();
  await expect(image).not.toHaveAttribute("src", /.+/);
});

test("broken or inaccessible image keeps an understandable fallback after rerender", async ({ page }) => {
  await installSearchAdapter(page, {
    itemCount: 2, names: ["a-bild.png", "b-bild.jpg"],
    kinds: ["image", "image"], extensions: ["png", "jpg"],
    imageModes: ["broken", "denied"],
  });
  await searchImageFixtures(page);
  await page.locator(".result-row").nth(0).click();
  await expect(page.locator("#preview-summary")).toContainText("Bild nicht lesbar");
  await expect(page.locator("#image-preview")).toBeHidden();
  await page.locator(".result-row").nth(0).click();
  await expect(page.locator("#preview-summary")).toContainText("Bild nicht lesbar");
  await page.locator(".result-row").nth(1).click();
  await expect(page.locator("#preview-summary")).toContainText("Datei nicht verfügbar");
  await expect(page.locator("#image-preview")).toBeHidden();
  await expect(page.locator("#preview-visual")).toBeVisible();
});

test("slow raster request cannot overwrite a newer selection", async ({ page }) => {
  await installSearchAdapter(page, {
    itemCount: 3, names: ["a-bild.png", "b-bild.png", "c-bild.png"],
    kinds: ["image", "image", "image"], extensions: ["png", "png", "png"],
    delayFirstImage: true,
  });
  await searchImageFixtures(page);
  const requests = () => page.evaluate(() =>
    (window as typeof window & { __imageRequests?: string[] }).__imageRequests ?? []);
  await page.locator(".result-row").nth(0).click();
  await expect.poll(requests).toEqual(["invoice-key-0"]);
  await page.locator(".result-row").nth(1).click();
  await page.locator(".result-row").nth(2).click();
  await expect(page.locator("#image-preview")).toBeHidden();
  await page.evaluate(() =>
    (window as typeof window & { __releaseImage?: () => void }).__releaseImage?.());
  await expect(page.locator("#image-preview")).toBeVisible();
  await expect.poll(() => page.locator("#image-preview").evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(4);
  await expect(page.locator("#preview-name")).toHaveText("c-bild.png");
  await expect.poll(requests).toEqual(["invoice-key-0", "invoice-key-2"]);
});

for (const action of ["copy", "move"] as const) {
  test("preview " + action + " affects only the displayed file, not the multiple selection", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await installSearchAdapter(page, {
      itemCount: 2, names: ["a.pdf", "b.pdf"],
    });
    await page.goto("/");
    await expect(page.locator("#preview-actions")).toBeHidden();
    await page.locator("#choose-source-nav").click();
    await page.locator("#query-input").fill("pdf");
    await page.locator("#search-button").click();
    await expect(page.locator("#status-title")).toHaveText("2 Dateien gefunden");
    await page.locator(".result-row").nth(0).locator(".row-check").click();
    await page.locator(".result-row").nth(1).locator(".row-check").click();
    await expect(page.locator("#selection-summary")).toContainText("2 Dateien ausgewählt");
    await page.locator("#preview-" + action).click();
    await expect(page.locator("#file-action-summary")).toContainText("Nur Vorschau-Datei: b.pdf");
    await page.locator("#file-action-start").click();
    await expect(page.locator("#file-action-feedback")).toContainText("erfolgreich geprüft und gespeichert");
    const request = await page.evaluate(() => (window as typeof window & {
      __lastFileActionRequest?: Record<string, unknown>;
    }).__lastFileActionRequest);
    expect(request).toMatchObject({ action, rootPathKey: "test-root", pathKeys: ["invoice-key-1"], expectedIdentities: ["identity-1"] });
    await expect(page.locator("#file-action-start")).toBeDisabled();
    await page.locator("#file-action-cancel").click();
    await expect(page.locator("#selection-summary")).toHaveText(action === "copy" ? "2 Dateien ausgewählt." : "1 Datei ausgewählt.");
    await expect(page.locator(".result-row")).toHaveCount(action === "move" ? 1 : 2);
  });
}

for (const outcome of ["success", "unresolved", "cancel", "unsupported"] as const) {
  const trashed = outcome === "success" || outcome === "unresolved";
  test("native trash preview handles " + outcome + " without affecting other selected files", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await installSearchAdapter(page, { itemCount: 2, names: ["a.pdf", "b.pdf"], linuxTrash: outcome });
    await page.goto("/");
    await page.locator("#choose-source-nav").click();
    await page.locator("#query-input").fill("pdf");
    await page.locator("#search-button").click();
    await expect(page.locator("#status-title")).toHaveText("2 Dateien gefunden");
    await page.locator(".result-row").nth(0).locator(".row-check").click();
    await page.locator(".result-row").nth(1).locator(".row-check").click();
    await page.locator("#preview-trash").click();
    await expect(page.locator("#file-action-summary")).toContainText("Nur Vorschau-Datei: b.pdf");
    await expect(page.locator("#file-action-create-folder-label")).toBeHidden();
    await page.locator("#file-action-start").click();
    await expect(page.locator("#file-action-feedback")).toContainText(
      trashed ? "Datei im Systempapierkorb" : outcome === "cancel" ? "Papierkorb nicht bestätigt" : "Systempapierkorb nicht verfügbar");
    const request = await page.evaluate(() => (window as typeof window & {
      __lastFileActionRequest?: Record<string, unknown>;
    }).__lastFileActionRequest);
    expect(request).toMatchObject({
      action: "trash", pathKeys: ["invoice-key-1"], expectedIdentities: ["identity-1"],
      newFolderName: null, archiveName: null,
    });
    const recover = page.locator("#file-action-recover");
    if (outcome === "success") await expect(recover).toBeVisible();
    else await expect(recover).toBeHidden();
    await page.locator("#file-action-cancel").click();
    await expect(page.locator(".result-row")).toHaveCount(trashed ? 1 : 2);
    await expect(page.locator("#selection-summary")).toContainText(trashed ? "1 Datei ausgewählt" : "2 Dateien ausgewählt");
  });
}


test("built-in PDF search requires approved root and leaves ordinary query intact", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await installSearchAdapter(page, { itemCount: 1 });
  await page.goto("/");
  await page.locator("#query-input").fill("meine normale Suche");
  await page.locator("#settings-button").click();
  await page.locator('[data-builtin-preset="pdf"]').click();
  await expect(page.locator("#status-title")).toHaveText("Suchort fehlt");
  expect(await page.evaluate(() => (window as typeof window & { __lastSearchRequest?: unknown }).__lastSearchRequest)).toBeUndefined();
  await page.locator("#choose-source-nav").click();
  await expect(page.locator("#presets-quick")).toBeVisible();
  await page.locator("#presets-quick").click();
  await expect(page.locator('[data-builtin-preset="camera-photos"]')).toBeFocused();
  await page.locator('[data-builtin-preset="pdf"]').click();
  await expect(page.locator("#status-title")).toHaveText("1 Datei gefunden");
  const request = await page.evaluate(() => (window as typeof window & { __lastSearchRequest?: unknown }).__lastSearchRequest);
  expect(request).toMatchObject({ rootPathKey: "test-root", query: "", builtinPreset: "pdf", fileTypes: [], searchContents: false });
  await expect(page.locator("#query-input")).toHaveValue("meine normale Suche");
});


test("metadata quick presets send only an explicit profile and the approved root", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await installSearchAdapter(page, { itemCount: 1 });
  await page.goto("/");
  await page.locator("#choose-source-nav").click();
  for (const profile of ["large-files", "recently-modified", "long-unchanged"]) {
    await page.locator("#presets-quick").click();
    await page.locator('[data-builtin-preset="' + profile + '"]').click();
    await expect.poll(() => page.evaluate(() => (window as typeof window & {
      __lastSearchRequest?: { builtinPreset?: string };
    }).__lastSearchRequest?.builtinPreset)).toBe(profile);
    await expect(page.locator("#status-title")).toHaveText("1 Datei gefunden");
    const request = await page.evaluate(() => (window as typeof window & {
      __lastSearchRequest?: unknown;
    }).__lastSearchRequest);
    expect(request).toMatchObject({
      rootPathKey: "test-root", query: "", fileTypes: [], searchContents: false,
    });
  }
});


test("metadata sorting in both directions keeps unknown dates and owners last", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await installSearchAdapter(page, {
    itemCount: 4, names: ["a.pdf", "b.pdf", "c.pdf", "d.pdf"],
    sizes: [30, 10, 40, 20], createdTimes: [2000, null, 1000, 0],
    ownerUids: [1000, null, 42, 0], folders: ["/z", "/a", "/z", "/z"],
    extensions: ["pdf", "txt", "wav", "jpg"],
  });
  await page.goto("/");
  await page.locator("#choose-source-nav").click();
  await page.locator("#query-input").fill("test");
  await page.locator("#search-button").click();
  await expect(page.locator("#status-title")).toHaveText("4 Dateien gefunden");
  const order = async (mode: string, expected: string[]) => {
    await page.locator("#sort-select").selectOption(mode);
    await expect(page.locator(".file-name")).toHaveText(expected);
  };
  await order("created-asc", ["d.pdf", "c.pdf", "a.pdf", "b.pdf"]);
  await order("created-desc", ["a.pdf", "c.pdf", "d.pdf", "b.pdf"]);
  await order("owner-asc", ["d.pdf", "c.pdf", "a.pdf", "b.pdf"]);
  await order("owner-desc", ["a.pdf", "c.pdf", "d.pdf", "b.pdf"]);
  await order("size-asc", ["b.pdf", "d.pdf", "a.pdf", "c.pdf"]);
  await order("size-desc", ["c.pdf", "a.pdf", "d.pdf", "b.pdf"]);
  await order("folder-asc", ["b.pdf", "a.pdf", "c.pdf", "d.pdf"]);
  await order("count-desc", ["a.pdf", "c.pdf", "d.pdf", "b.pdf"]);
  await order("count-asc", ["b.pdf", "a.pdf", "c.pdf", "d.pdf"]);
  await order("type-asc", ["d.pdf", "a.pdf", "b.pdf", "c.pdf"]);
});


test("resource monitor shows real units and stops sampling when the window is not visible", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await installSearchAdapter(page, { resources: true });
  await page.goto("/");
  await expect(page.locator("#resource-monitor")).toBeHidden();
  expect(await page.evaluate(() => (window as typeof window & { __resourceCalls?: number }).__resourceCalls ?? 0)).toBe(0);
  await page.locator("#settings-button").click();
  await expect(page.locator("#settings-live-statistics")).not.toBeChecked();
  await page.locator("#settings-live-statistics").check();
  await page.keyboard.press("Escape");
  await expect(page.locator("#resource-summary")).toHaveText("Haupt CPU 125 % · RAM 64 MiB");
  await page.locator("#resource-summary").click();
  await expect(page.locator("#resource-detail")).toContainText("SWAP: 0 MiB");
  await expect(page.locator("#resource-detail")).toContainText("Lesen: –");
  await expect(page.locator("#resource-detail")).toContainText("Schreiben: 1 MiB/s");
  const calls = await page.evaluate(() => {
    const runtime = window as typeof window & { __resourceCalls?: number; __resourceVisible?: boolean };
    runtime.__resourceVisible = false;
    return runtime.__resourceCalls;
  });
  await page.waitForTimeout(2400);
  expect(await page.evaluate(() => (window as typeof window & { __resourceCalls?: number }).__resourceCalls)).toBe(calls);
  await page.evaluate(() => {
    (window as typeof window & { __resourceVisible?: boolean }).__resourceVisible = true;
  });
  await expect.poll(() => page.evaluate(() => (window as typeof window & { __resourceCalls?: number }).__resourceCalls)).toBeGreaterThan(calls ?? 0);
  await page.locator("#settings-button").click();
  await page.locator("#settings-live-statistics").uncheck();
  await page.keyboard.press("Escape");
  await expect(page.locator("#resource-monitor")).toBeHidden();
  const stoppedCalls = await page.evaluate(() => (window as typeof window & { __resourceCalls?: number }).__resourceCalls);
  await page.waitForTimeout(2400);
  expect(await page.evaluate(() => (window as typeof window & { __resourceCalls?: number }).__resourceCalls)).toBe(stoppedCalls);
});


test("all eight window edges delegate a primary pointer gesture exactly once", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await installSearchAdapter(page, { resize: true });
  await page.goto("/");
  const directions = ["North", "South", "East", "West", "NorthEast", "NorthWest", "SouthEast", "SouthWest"];
  const calls = () => page.evaluate(() => (window as typeof window & { __resizeDirections?: string[] }).__resizeDirections ?? []);
  for (const direction of directions) {
    const handle = page.locator('[data-resize-direction="' + direction + '"]');
    await expect(handle).toBeVisible();
    await handle.dispatchEvent("pointerdown", { isPrimary: true, button: 0, pointerType: "mouse", bubbles: true });
  }
  await expect.poll(calls).toEqual(directions);
  const handle = page.locator('[data-resize-direction="North"]');
  await handle.dispatchEvent("pointerdown", { isPrimary: true, button: 2, pointerType: "mouse", bubbles: true });
  await handle.dispatchEvent("pointerdown", { isPrimary: true, button: 0, pointerType: "touch", bubbles: true });
  await page.locator("#settings-button").click();
  await handle.dispatchEvent("pointerdown", { isPrimary: true, button: 0, pointerType: "mouse", bubbles: true });
  expect(await calls()).toEqual(directions);
});

test("browser without a desktop resize adapter has no active window handles", async ({ page }) => {
  await installSearchAdapter(page);
  await page.goto("/");
  await expect(page.locator("#window-resize-handles")).toBeHidden();
});


test("preview splitter is keyboard and pointer adjustable, bounded, and resets", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await installSearchAdapter(page);
  await page.goto("/");
  const splitter = page.getByRole("separator", { name: "Breite der Vorschau" });
  const preview = page.locator("#preview-pane");
  const width = () => preview.evaluate((element) => element.offsetWidth);
  await expect(splitter).toBeVisible();
  const original = await width();
  await splitter.focus();
  await splitter.press("ArrowLeft");
  await expect.poll(width).toBe(original + 10);
  await splitter.press("End");
  await expect.poll(width).toBe(160);
  await splitter.press("Home");
  await expect.poll(width).toBe(Number(await splitter.getAttribute("aria-valuemax")));
  await splitter.press("Enter");
  await expect.poll(width).toBe(original);
  const box = await splitter.boundingBox();
  if (!box) throw new Error("Missing splitter geometry");
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2 - 30, box.y + box.height / 2, { steps: 3 });
  await page.mouse.up();
  await expect.poll(width).toBeGreaterThan(original);
  await splitter.press("Enter");
  await expect.poll(width).toBe(original);
  await page.setViewportSize({ width: 700, height: 800 });
  await expect(splitter).toBeHidden();
});


test("preview height splitter preserves details, resets and follows themes", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await installSearchAdapter(page);
  await page.goto("/");
  const splitter = page.getByRole("separator", { name: "Höhe der Bild- und Textvorschau" });
  const media = page.locator("#preview-media");
  const height = () => media.evaluate((element) => element.offsetHeight);
  await expect(splitter).toBeVisible();
  const original = await height();
  await splitter.focus();
  await splitter.press("ArrowDown");
  await expect.poll(height).toBe(original + 10);
  await splitter.press("ArrowLeft");
  await expect.poll(height).toBe(original + 10);
  await splitter.press("End");
  await expect.poll(height).toBe(64);
  await splitter.press("Home");
  await expect.poll(height).toBe(Number(await splitter.getAttribute("aria-valuemax")));
  await expect.poll(() => page.locator("#preview-content").evaluate((element) => element.clientHeight)).toBeGreaterThanOrEqual(96);
  await splitter.press("Enter");
  await expect.poll(height).toBe(original);
  for (const theme of themes) {
    await page.locator("#theme-select").selectOption(theme);
    await expect.poll(height).toBe(original);
  }
  const box = await splitter.boundingBox();
  if (!box) throw new Error("Missing height splitter geometry");
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2 + 30, { steps: 3 });
  await page.mouse.up();
  await expect.poll(height).toBeGreaterThan(original);
  await splitter.press("Enter");
  await expect.poll(height).toBe(original);
  await page.setViewportSize({ width: 700, height: 800 });
  await expect(splitter).toBeHidden();
});


test("detached results projection is bounded and rejects stale revisions", () => {
  let reads = 0;
  const rows = Array.from({ length: 20_000 }, (_, i) => ({
    id: String(i),
    get displayName() { reads++; return "Datei " + i; },
    path: "/fixture/" + i, pathKey: "PRIVATE-KEY-" + i,
    fileIdentity: "PRIVATE-IDENTITY", kind: "document", sizeBytes: i, modifiedAt: null,
  }));
  const source: ResultWindowSource = {
    session: "test-session", revision: 3, rows, selectedIds: new Set(["19999"]),
    previewId: "19999", searching: false, limitReached: true,
  };
  expect(readResultWindowPage(source, { session: "old-session", revision: 3, offset: 0 })).toEqual({ status: "stale" });
  expect(readResultWindowPage(source, { session: source.session, revision: 2, offset: 0 })).toEqual({ status: "stale" });
  for (const offset of [-1, 0.1, NaN, 20_001]) {
    expect(readResultWindowPage(source, { session: source.session, revision: 3, offset })).toEqual({ status: "invalid" });
  }
  expect(reads).toBe(0);
  const page = readResultWindowPage(source, { session: source.session, revision: 3, offset: 20_000 - RESULT_WINDOW_PAGE_SIZE });
  expect(page.status).toBe("ok");
  if (page.status !== "ok") throw new Error("Missing page");
  expect(page.rows).toHaveLength(RESULT_WINDOW_PAGE_SIZE);
  expect(reads).toBeLessThanOrEqual(RESULT_WINDOW_PAGE_SIZE * 2);
  expect(page.total).toBe(20_000);
  expect(page.limitReached).toBe(true);
  expect(page.nextOffset).toBeNull();
  expect(page.rows.at(-1)).toMatchObject({ index: 19999, selected: true, previewed: true });
  expect(JSON.stringify(page)).not.toContain("PRIVATE-");
  expect(JSON.stringify(page)).not.toContain('"id"');
});

test("detached results projection bounds display strings and preserves unknown metadata", () => {
  const source: ResultWindowSource = {
    session: "session", revision: 0, selectedIds: new Set(), previewId: null,
    searching: true, limitReached: false,
    rows: [{ id: "a", displayName: "x".repeat(255) + "😀", path: "y".repeat(1200),
      kind: "unexpected", sizeBytes: -1, modifiedAt: Infinity }],
  };
  const page = readResultWindowPage(source, { session: "session", revision: 0, offset: 0 });
  if (page.status !== "ok") throw new Error("Missing page");
  expect(page.rows[0]).toMatchObject({
    name: "x".repeat(255), path: "y".repeat(1024), nameTruncated: true, pathTruncated: true,
    kind: "other", sizeBytes: null, modifiedAt: null, selected: false, previewed: false,
  });
  expect(page.searching).toBe(true);
  const empty = readResultWindowPage({ ...source, rows: [] }, { session: "session", revision: 0, offset: 0 });
  expect(empty).toMatchObject({ status: "ok", rows: [], total: 0, nextOffset: null });
});


test("detached results authority rejects obsolete pages after selection, order and search replacement", () => {
  let counter = 0;
  const first = { id: "a", displayName: "a", path: "/fixture/a", kind: "text", sizeBytes: 1, modifiedAt: null };
  const second = { ...first, id: "b", displayName: "b", path: "/fixture/b" };
  let rows = [first, second];
  const selectedIds = new Set<string>();
  let previewId: string | null = null;
  let searching = true;
  const authority = createResultWindowState(() => ({
    rows, selectedIds, previewId, searching, limitReached: false,
  }), () => "session-" + ++counter);
  const initial = { ...authority.describe(), offset: 0 };
  expect(authority.readPage(initial)).toMatchObject({ status: "ok", total: 2, searching: true });
  selectedIds.add("a");
  previewId = "a";
  authority.invalidate();
  expect(authority.readPage(initial)).toEqual({ status: "stale" });
  const selected = { ...authority.describe(), offset: 0 };
  expect(authority.readPage(selected)).toMatchObject({ status: "ok",
    rows: [{ selected: true, previewed: true }, { selected: false, previewed: false }] });
  rows = [second, first];
  authority.invalidate();
  expect(authority.readPage(selected)).toEqual({ status: "stale" });
  expect(authority.readPage({ ...authority.describe(), offset: 0 })).toMatchObject({
    status: "ok", rows: [{ name: "b" }, { name: "a", selected: true }] });
  searching = false;
  authority.invalidate();
  expect(authority.describe().searching).toBe(false);
  const old = { ...authority.describe(), offset: 0 };
  rows = [];
  selectedIds.clear();
  previewId = null;
  authority.reset();
  expect(authority.describe()).toMatchObject({ session: "session-2", revision: 0, total: 0 });
  expect(authority.readPage(old)).toEqual({ status: "stale" });
});


test("detached window button is desktop-only, single-flight and recovers after failure", async ({ page }) => {
  await installSearchAdapter(page, { detachedWindow: true });
  await page.goto("/");
  const open = page.getByRole("button", { name: "Trefferfenster öffnen" });
  await expect(open).toBeHidden();
  await page.locator("#choose-source-nav").click();
  await page.locator("#query-input").fill("rechnung 2025");
  await page.locator("#search-button").click();
  await expect(page.locator("#status-title")).toHaveText("1 Datei gefunden");
  await expect(open).toBeVisible();
  for (const theme of themes) {
    await page.locator("#theme-select").selectOption(theme);
    await expect(open).toBeVisible();
  }
  await open.focus();
  await expect(open).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(open).toBeDisabled();
  await page.evaluate(() => document.getElementById("open-results-window")?.click());
  await expect.poll(() => page.evaluate(() => (window as any).__detachedOpens)).toBe(1);
  await page.evaluate(() => (window as any).__releaseDetachedOpen(true));
  await expect(page.locator("#status-title")).toHaveText("Trefferfenster nicht geöffnet");
  await expect(open).toBeEnabled();
  await open.click();
  await expect.poll(() => page.evaluate(() => (window as any).__detachedOpens)).toBe(2);
  await page.evaluate(() => (window as any).__releaseDetachedOpen(false));
  await expect(open).toBeEnabled();
  await page.setViewportSize({ width: 640, height: 480 });
  await expect(open).toBeVisible();
});

test("detached window button stays hidden without desktop support", async ({ page }) => {
  await installSearchAdapter(page);
  await page.goto("/");
  await page.locator("#choose-source-nav").click();
  await page.locator("#query-input").fill("rechnung 2025");
  await page.locator("#search-button").click();
  await expect(page.locator("#status-title")).toHaveText("1 Datei gefunden");
  await expect(page.locator("#open-results-window")).toBeHidden();
});


test("live statistics default off and rebuild current results only after opt-in", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await installSearchAdapter(page, { itemCount: 6 });
  await page.goto("/");
  await page.locator("#choose-source-nav").click();
  await page.locator("#query-input").fill("rechnung");
  await page.locator("#search-button").click();
  await expect(page.locator("#status-title")).toHaveText("6 Dateien gefunden");
  await expect(page.locator("#insights-toggle")).toBeHidden();
  await expect(page.locator("#insights-legend li")).toHaveCount(0);
  await page.locator("#settings-button").click();
  await expect(page.locator("#settings-live-statistics")).not.toBeChecked();
  await page.locator("#settings-live-statistics").check();
  await page.keyboard.press("Escape");
  await expect(page.locator("#insights-total")).toContainText("Angezeigt: 6");
  await expect(page.locator("#insights-panel")).toBeVisible();
  await page.locator("#settings-button").click();
  await page.locator("#settings-live-statistics").uncheck();
  await page.keyboard.press("Escape");
  await expect(page.locator("#insights-panel")).toBeHidden();
  await expect(page.locator("#insights-legend li")).toHaveCount(0);
  await expect(page.locator(".result-row")).toHaveCount(6);
});

test("preview zoom is local, bounded and resets when a different file is shown", async ({ page }) => {
  await installSearchAdapter(page, { itemCount: 2, names: ["a.txt", "b.txt"], extensions: ["txt", "txt"] });
  await searchImageFixtures(page);
  await page.locator(".result-row").nth(0).click();
  const preview = page.locator("#text-preview");
  await expect(preview).toBeVisible();
  const before = await preview.evaluate(el => getComputedStyle(el).fontSize);
  await preview.dispatchEvent("wheel", { ctrlKey: true, deltaY: -120, bubbles: true, cancelable: true });
  await expect.poll(() => preview.evaluate(el => parseFloat(getComputedStyle(el).fontSize))).toBeGreaterThan(parseFloat(before));
  await page.locator(".result-row").nth(1).click();
  await expect.poll(() => preview.evaluate(el => getComputedStyle(el).fontSize)).toBe(before);
});

test("local audio is loaded without autoplay and cleared on another file", async ({ page }) => {
  await installSearchAdapter(page, { itemCount: 2, names: ["a.wav", "b.pdf"], kinds: ["audio", "document"], extensions: ["wav", "pdf"] });
  await searchImageFixtures(page);
  await page.locator(".result-row").nth(0).click();
  const audio = page.locator("#audio-preview");
  await expect(audio).toBeVisible();
  await expect.poll(() => audio.evaluate((el: HTMLAudioElement) => el.readyState)).toBeGreaterThan(0);
  expect(await audio.evaluate((el: HTMLAudioElement) => el.paused)).toBe(true);
  await audio.evaluate((el: HTMLAudioElement) => el.play());
  await expect.poll(() => audio.evaluate((el: HTMLAudioElement) => el.currentTime)).toBeGreaterThan(0);
  await page.locator(".result-row").nth(1).click();
  expect(await audio.evaluate((el: HTMLAudioElement) => el.paused)).toBe(true);
  await expect(audio).toBeHidden();
  await expect(audio).not.toHaveAttribute("src", /.+/);
});

test("oversized video offers the system player instead of loading a buffer", async ({ page }) => {
  await installSearchAdapter(page, { itemCount: 1, names: ["a.mp4"], extensions: ["mp4"], sizes: [17 * 1024 * 1024] });
  await searchImageFixtures(page);
  await page.locator(".result-row").click();
  await expect(page.locator("#media-preview-status")).toContainText("16 MiB");
  await expect(page.locator("#video-preview")).toBeHidden();
  await expect(page.locator("#media-preview-open")).toBeVisible();
});

for (const action of ["copy", "move", "trash"] as const) {
  test("preview " + action + " targets unchecked C; batch action targets checked A and B", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await installSearchAdapter(page, { itemCount: 3, names: ["a.pdf", "b.pdf", "c.pdf"], linuxTrash: "success" });
    await searchImageFixtures(page);
    const rows = page.locator(".result-row");
    await rows.nth(0).locator(".row-check").click();
    await rows.nth(1).locator(".row-check").click();
    await rows.nth(2).locator(".file-name").click();
    await expect(rows.nth(2)).toHaveAttribute("aria-pressed", "false");
    await expect(rows.nth(2)).toHaveAttribute("aria-current", "true");
    await expect(page.locator("#preview-name")).toHaveText("c.pdf");
    await expect(page.locator("#selection-summary")).toHaveText("2 Dateien ausgewählt.");
    await page.locator("#preview-" + action).click();
    await expect(page.locator("#file-action-summary")).toContainText("Nur Vorschau-Datei: c.pdf");
    await page.locator("#file-action-start").click();
    await expect(page.locator("#file-action-start")).toBeDisabled();
    const request = () => page.evaluate(() => (window as typeof window & {
      __lastFileActionRequest?: Record<string, unknown>;
    }).__lastFileActionRequest);
    await expect.poll(request).toMatchObject({ action, pathKeys: ["invoice-key-2"] });
    await expect(page.locator("#file-action-feedback")).toContainText(action === "trash" ? "Datei im Systempapierkorb" : "erfolgreich geprüft und gespeichert");
    await page.locator("#file-action-cancel").click();
    await expect(page.locator("#selection-summary")).toHaveText("2 Dateien ausgewählt.");
    await page.locator("#action-copy").click();
    await page.locator("#file-action-start").click();
    await expect.poll(request).toMatchObject({ action: "copy", pathKeys: ["invoice-key-0", "invoice-key-1"] });
    await expect(page.locator("#file-action-feedback")).toContainText("erfolgreich geprüft und gespeichert");
  });
}

test("real WebM video decodes, plays, zooms and releases its source on selection change", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await installSearchAdapter(page, { itemCount: 2, names: ["a.webm", "b.pdf"], kinds: ["text", "document"], extensions: ["webm", "pdf"] });
  await searchImageFixtures(page);
  await page.locator(".result-row").nth(0).locator(".file-name").click();
  const video = page.locator("#video-preview");
  await expect(video).toBeVisible();
  await expect.poll(() => video.evaluate((el: HTMLVideoElement) => el.videoWidth)).toBe(16);
  expect(await video.evaluate((el: HTMLVideoElement) => el.paused)).toBe(true);
  await video.evaluate((el: HTMLVideoElement) => el.play());
  await expect.poll(() => video.evaluate((el: HTMLVideoElement) => el.currentTime)).toBeGreaterThan(0);
  const viewport = page.locator("#video-preview-scroll");
  await viewport.dispatchEvent("wheel", { ctrlKey: true, deltaY: -120, bubbles: true, cancelable: true });
  await expect.poll(() => video.evaluate(el => (el as HTMLElement).style.width)).toBe("110%");
  const previous = await video.getAttribute("src");
  expect(previous).toMatch(/^blob:/);
  await page.locator(".result-row").nth(1).locator(".file-name").click();
  await expect(video).toBeHidden();
  await expect(video).not.toHaveAttribute("src", /.+/);
  expect(await video.evaluate((el: HTMLVideoElement) => el.paused)).toBe(true);
  expect(await page.evaluate(async url => {
    try { await fetch(url!); return false; } catch { return true; }
  }, previous)).toBe(true);
});

test("late media response cannot replace the currently selected file", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await installSearchAdapter(page, { itemCount: 3, names: ["a.wav", "b.webm", "c.pdf"], extensions: ["wav", "webm", "pdf"], delayFirstMedia: true });
  await searchImageFixtures(page);
  const rows = page.locator(".result-row");
  await rows.nth(0).locator(".file-name").click();
  await expect.poll(() => page.evaluate(() => (window as typeof window & { __mediaRequests?: string[] }).__mediaRequests)).toEqual(["invoice-key-0"]);
  await rows.nth(1).locator(".file-name").click();
  await rows.nth(2).locator(".file-name").click();
  await page.evaluate(() => (window as typeof window & { __releaseMedia?: () => void }).__releaseMedia?.());
  await expect(page.locator("#preview-name")).toHaveText("c.pdf");
  await expect(page.locator("#media-preview")).toBeHidden();
  await expect(page.locator("#audio-preview")).not.toHaveAttribute("src", /.+/);
  await expect(page.locator("#video-preview")).not.toHaveAttribute("src", /.+/);
  await rows.nth(1).locator(".file-name").click();
  await expect.poll(() => page.locator("#video-preview").evaluate((el: HTMLVideoElement) => el.videoWidth)).toBe(16);
  await expect.poll(() => page.evaluate(() => (window as typeof window & { __mediaRequests?: string[] }).__mediaRequests)).toEqual(["invoice-key-0", "invoice-key-1"]);
});
