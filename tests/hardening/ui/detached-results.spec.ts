import { expect, test } from "@playwright/test";

test("detached results page displays bounded read-only rows and navigation", async ({ page }) => {
  await page.addInitScript(() => {
    Object.assign(window, { __DATEIFINDER_RESULTS_TEST_REQUEST__: async (offset: number) => {
      const total = 130;
      const end = Math.min(total, offset + 64);
      return { status: "ok", session: "test", revision: 1, offset, total,
        nextOffset: end < total ? end : null, searching: false, limitReached: true, theme: "purple",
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
  await page.getByRole("button", { name: "Weiter" }).click();
  await expect(page.locator("#detached-range")).toHaveText("65–128");
  await page.getByRole("button", { name: "Weiter" }).click();
  await expect(page.locator("#detached-rows tr")).toHaveCount(2);
  await expect(page.getByRole("button", { name: "Weiter" })).toBeDisabled();
  await page.getByRole("button", { name: "Zurück" }).click();
  await expect(page.locator("#detached-range")).toHaveText("65–128");
  await page.setViewportSize({ width: 480, height: 320 });
  await expect(page.getByRole("button", { name: "Aktualisieren" })).toBeVisible();
});
