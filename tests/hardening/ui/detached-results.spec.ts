import { expect, test } from "@playwright/test";

test("detached results page displays bounded read-only rows and navigation", async ({ page }) => {
  await page.addInitScript(() => {
    Object.assign(window, { __DATEIFINDER_RESULTS_TEST_REQUEST__: async (offset: number) => {
      const total = 130;
      const end = Math.min(total, offset + 64);
      return { status: "ok", session: "test", revision: 1, offset, total,
        nextOffset: end < total ? end : null, searching: false, limitReached: true, theme: "purple", selectionApplied: null, actionApplied: null,
        actions: { selectedCount: 1, copy: true, move: true, zip: true, trash: false },
        filtered: false, sourceTotal: total, folders: { groups: [{ label: "/fixture/<img src=x>", count: 100 }, { label: "B", count: 20 }], otherCount: 0, unknownCount: 10 },
        summary: { image: 0, document: 0, audio: 0, other: 130, totalBytes: 133120, years: [], olderYears: 0, undated: 130, sizes: [0,130,0,0,0,0,0] },
        rows: Array.from({ length: end - offset }, (_, i) => ({
          index: offset + i, name: "Datei " + (offset + i), path: "/fixture/<img src=x>",
          nameTruncated: false, pathTruncated: false, kind: "text", sizeBytes: 1024,
          modifiedAt: null, selected: i === 0, previewed: false,
        })) };
    } });
  });
  await page.goto("/results.html");
  await expect(page.locator("#detached-count")).toHaveText("130 Treffer");
  await expect(page.locator("#detached-rows tr")).toHaveCount(64);
  await expect(page.locator("body")).toHaveAttribute("data-theme", "purple");
  await expect(page.getByRole("status")).toContainText("Liste unvollständig");
  await expect(page.locator("#detached-rows img")).toHaveCount(0);
  await page.getByText("Ordnergruppen", { exact: true }).click();
  await expect(page.locator("#detached-folder-list li")).toHaveCount(3);
  await expect(page.locator("#detached-folder-list")).toContainText("Unbekannter Ordner: 10");
  await expect(page.locator("#detached-folder-list img")).toHaveCount(0);
  await page.getByText("Ordnergruppen", { exact: true }).click();
  await page.getByText("Trefferstatistik", { exact: true }).click();
  await expect(page.locator("#detached-summary-text")).toContainText("Begrenzt: 130");
  await expect(page.locator("#detached-summary-legend")).toHaveText("Sonstige: 130");
  await page.getByLabel("Auswertung").selectOption("year");
  await expect(page.locator("#detached-summary-legend")).toHaveText("Ohne Datum: 130");
  await page.getByLabel("Auswertung").selectOption("size");
  await expect(page.locator("#detached-summary-legend")).toHaveText("Unter 1 MiB: 130");
  await page.getByLabel("Auswertung").selectOption("type");
  await page.getByRole("button", { name: "Weiter" }).click();
  await expect(page.locator("#detached-range")).toHaveText("65–128");
  await expect(page.locator("#detached-summary-legend")).toHaveText("Sonstige: 130");
  await page.getByRole("button", { name: "Weiter" }).click();
  await expect(page.locator("#detached-rows tr")).toHaveCount(2);
  await expect(page.getByRole("button", { name: "Weiter" })).toBeDisabled();
  await page.getByRole("navigation", { name: "Trefferseiten", exact: true }).getByRole("button", { name: "‹ Zurück", exact: true }).click();
  await expect(page.locator("#detached-range")).toHaveText("65–128");
  await page.setViewportSize({ width: 480, height: 320 });
  await expect(page.getByRole("button", { name: "Aktualisieren" })).toBeVisible();
});


test("detached selection is versioned, acknowledged, and rejects stale coordinates", async ({ page }) => {
  await page.addInitScript(() => {
    let revision = 1;
    let selected = false;
    Object.assign(window, { __DATEIFINDER_RESULTS_TEST_REQUEST__: async (_offset: number, selection?: { session: string; revision: number; index: number; selected: boolean }) => {
      let selectionApplied: boolean | null = null;
      if (selection) {
        selectionApplied = selection.session === "test" && selection.revision === revision && selection.index === 0;
        if (selectionApplied) { selected = selection.selected; revision++; }
      }
      return { status: "ok", session: "test", revision, offset: 0, total: 1, nextOffset: null,
        searching: false, limitReached: false, theme: "cyan", selectionApplied, actionApplied: null,
        actions: { selectedCount: selected ? 1 : 0, copy: selected, move: selected, zip: selected, trash: selected }, summary: null, filtered: false, sourceTotal: 1, folders: null,
        rows: [{ index: 0, name: "Datei", path: "/fixture/datei", nameTruncated: false,
          pathTruncated: false, kind: "text", sizeBytes: 1, modifiedAt: null, selected, previewed: selected }] };
    }, __advanceResultsRevision__: () => { revision++; } });
  });
  await page.goto("/results.html");
  const checkbox = page.getByRole("checkbox", { name: "Auswählen: Datei" });
  await expect(checkbox).not.toBeChecked();
  await expect(page.locator("#detached-statistics")).toBeHidden();
  await expect(page.locator("#detached-folders")).toBeHidden();
  await checkbox.click();
  await expect(checkbox).toBeChecked();
  await page.evaluate(() => (window as unknown as { __advanceResultsRevision__: () => void }).__advanceResultsRevision__());
  await checkbox.click();
  await expect(page.getByRole("status")).toContainText("Auswahl nicht übernommen");
  await expect(checkbox).toBeChecked();
  await checkbox.click();
  await expect(checkbox).not.toBeChecked();
});


test("detached action sends only a versioned dialog intent", async ({ page }) => {
  await page.addInitScript(() => {
    Object.assign(window, { __DATEIFINDER_RESULTS_TEST_REQUEST__: async (_offset: number, _selection: unknown, action: unknown) => {
      if (action) Object.assign(window, { __lastDetachedAction__: action });
      return { status: "ok", session: "test", revision: 3, offset: 0, total: 1, nextOffset: null,
        searching: false, limitReached: false, theme: "cyan", selectionApplied: null,
        actionApplied: action ? true : null,
        actions: { selectedCount: 1, copy: !action, move: !action, zip: !action, trash: false }, summary: null, filtered: false, sourceTotal: 1, folders: null,
        rows: [{ index: 0, name: "Datei", path: "/fixture/datei", nameTruncated: false,
          pathTruncated: false, kind: "text", sizeBytes: 1, modifiedAt: null, selected: true, previewed: true }] };
    } });
  });
  await page.goto("/results.html");
  await expect(page.getByRole("button", { name: "Papierkorb", exact: true })).toBeDisabled();
  await page.getByRole("button", { name: "Kopieren", exact: true }).click();
  await expect(page.getByRole("status")).toContainText("Bestätigung im Hauptfenster geöffnet");
  expect(await page.evaluate(() => (window as unknown as { __lastDetachedAction__: unknown }).__lastDetachedAction__))
    .toEqual({ session: "test", revision: 3, action: "copy" });
  await expect(page.getByRole("button", { name: "Verschieben", exact: true })).toBeDisabled();
});


test("detached summary reuses bounded all-result aggregates", async () => {
  const { addFindingsBatch, createFindingsStats, detachedFindingsSummary, validDetachedFindingsSummary } = await import("../../../src/findings-insights");
  const stats = createFindingsStats();
  addFindingsBatch(stats, Array.from({ length: 20_000 }, (_, i) => ({ kind: i % 2 ? "image" : "text", sizeBytes: 1, modifiedAt: null })));
  const summary = detachedFindingsSummary(stats, 20_000);
  expect(summary).toEqual({ image: 10_000, document: 0, audio: 0, other: 10_000, totalBytes: 20_000, years: [], olderYears: 0, undated: 20_000, sizes: [0,20_000,0,0,0,0,0] });
  expect(detachedFindingsSummary(stats, 19_999)).toBeNull();
  expect(validDetachedFindingsSummary({ ...summary, path: "/private" }, 20_000)).toBe(false);
  expect(validDetachedFindingsSummary({ ...summary, other: 1 }, 20_000)).toBe(false);
});


test("year and size summaries preserve all counts including older and unknown", async () => {
  const { addFindingsBatch, createFindingsStats, detachedFindingsSummary, validDetachedFindingsSummary } = await import("../../../src/findings-insights");
  const stats = createFindingsStats();
  addFindingsBatch(stats, [...Array.from({ length: 6 }, (_, i) => ({ kind: "image", sizeBytes: i === 0 ? 0 : 1024 * 1024, modifiedAt: new Date(2026 - i, 6, 1).getTime() })), { kind: "text", sizeBytes: -1, modifiedAt: null }]);
  const summary = detachedFindingsSummary(stats, 7);
  expect(summary?.years.map(g => g.year)).toEqual([2026,2025,2024,2023,2022]);
  expect(summary?.olderYears).toBe(1);
  expect(summary?.undated).toBe(1);
  expect(summary?.sizes).toEqual([1,0,5,0,0,0,1]);
  expect(validDetachedFindingsSummary({ ...summary, sizes: [0,0,0,0,0,0,0] }, 7)).toBe(false);
  expect(validDetachedFindingsSummary({ ...summary, years: [{year:2026,count:3},{year:2026,count:2}], olderYears: 0, undated: 2 }, 7)).toBe(false);
});


test("chart filter requests whole-result projection and blocks actions until reset", async ({ page }) => {
  await page.addInitScript(() => {
    let statisticsEnabled = true;
    Object.assign(window, {
      __setStatisticsEnabled__: (enabled: boolean) => { statisticsEnabled = enabled; },
      __DATEIFINDER_RESULTS_TEST_REQUEST__: async (_offset: number, _selection: unknown, _action: unknown, filter?: { session: string; filter: { mode: string; key: string } }) => {
      Object.assign(window, { __lastChartFilter__: filter ?? null });
      const filtered = statisticsEnabled && !!filter;
      return { status: "ok", session: filtered ? "filter:test" : "test", revision: 1,
        offset: 0, total: filtered ? 1 : 2, sourceTotal: 2, filtered, nextOffset: null,
        folders: statisticsEnabled ? { groups: [{ label: "Fixture", count: 2 }], otherCount: 0, unknownCount: 0 } : null,
        searching: false, limitReached: false, theme: "cyan", selectionApplied: null, actionApplied: null,
        actions: { selectedCount: 1, copy: !filtered, move: !filtered, zip: !filtered, trash: false },
        summary: statisticsEnabled ? { image: 1, document: 0, audio: 0, other: 1, totalBytes: 2, years: [], olderYears: 0, undated: 2, sizes: [0,2,0,0,0,0,0] } : null,
        rows: Array.from({ length: filtered ? 1 : 2 }, (_, index) => ({ index, name: index ? "Text" : "Bild", path: "/fixture", nameTruncated: false, pathTruncated: false, kind: index ? "text" : "image", sizeBytes: 1, modifiedAt: null, selected: true, previewed: false })) };
    } });
  });
  await page.goto("/results.html");
  await expect(page.locator("#detached-count")).toHaveText("2 Treffer");
  await page.getByText("Trefferstatistik", { exact: true }).click();
  const imageFilter = page.getByRole("button", { name: "Bilder: 1", exact: true });
  await imageFilter.focus();
  await expect(imageFilter).toBeFocused();
  await page.evaluate(() => {
    const node = document.querySelector("#detached-summary-legend button");
    Object.assign(window, { __initialFilterButton__: node });
    document.querySelector<HTMLButtonElement>("#detached-refresh")?.click();
  });
  await expect(page.getByRole("navigation", { name: "Trefferseiten", exact: true }).getByRole("button", { name: "↻ Aktualisieren", exact: true })).toBeEnabled();
  expect(await page.evaluate(() => document.querySelector("#detached-summary-legend button") === (window as unknown as { __initialFilterButton__: unknown }).__initialFilterButton__)).toBe(true);
  await expect(imageFilter).toBeFocused();
  await imageFilter.press("Enter");
  await expect(page.locator("#detached-count")).toHaveText("1 von 2 Treffer");
  expect(await page.evaluate(() => (window as unknown as { __lastChartFilter__: unknown }).__lastChartFilter__)).toEqual({ session: "test", filter: { mode: "type", key: "image" } });
  await expect(page.getByRole("checkbox")).toBeDisabled();
  await expect(page.getByRole("button", { name: "Kopieren", exact: true })).toBeDisabled();
  await page.getByRole("button", { name: "Filter zurücksetzen" }).click();
  await expect(page.locator("#detached-count")).toHaveText("2 Treffer");
  await expect(page.getByRole("button", { name: "Kopieren", exact: true })).toBeEnabled();
  await page.locator("#detached-summary-chart .detached-filter-segment").first().click();
  await expect(page.locator("#detached-count")).toHaveText("1 von 2 Treffer");

  const refresh = page.getByRole("navigation", { name: "Trefferseiten", exact: true })
    .getByRole("button", { name: "↻ Aktualisieren", exact: true });
  const setStatisticsEnabled = (enabled: boolean) => page.evaluate((value) => {
    (window as unknown as { __setStatisticsEnabled__: (enabled: boolean) => void }).__setStatisticsEnabled__(value);
  }, enabled);
  await expect(page.locator("#detached-folders")).toBeVisible();
  await setStatisticsEnabled(false);
  await refresh.click();
  await expect(page.locator("#detached-count")).toHaveText("2 Treffer");
  await expect(page.locator("#detached-statistics")).toBeHidden();
  await expect(page.locator("#detached-folders")).toBeHidden();
  await expect(page.getByRole("button", { name: "Kopieren", exact: true })).toBeEnabled();
  await setStatisticsEnabled(true);
  await refresh.click();
  await expect(page.locator("#detached-statistics")).toBeVisible();
  await expect(page.locator("#detached-count")).toHaveText("2 Treffer");
  expect(await page.evaluate(() => (window as unknown as { __lastChartFilter__: unknown }).__lastChartFilter__)).toBeNull();
});
