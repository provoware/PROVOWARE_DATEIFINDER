import { expect, test } from "@playwright/test";
import { addFindingsBatch, createFindingsStats, detachedFindingsSummary } from "../../../src/findings-insights";
import { filterChartRows, groupResultFolders, parseChartFilter, projectFolderSummary, validFolderSummary, MAX_FOLDER_GROUPS } from "../../../src/result-insight-filter";

test("chart filtering matches aggregate boundaries and preserves original row order", () => {
  const rows = [
    { kind: "image", sizeBytes: 0, modifiedAt: new Date(2026, 6, 1).getTime() },
    { kind: "text", sizeBytes: 1024 * 1024, modifiedAt: null },
    { kind: "other", sizeBytes: -1, modifiedAt: new Date(2020, 6, 1).getTime() },
    { kind: "document", sizeBytes: 1024 * 1024 - 1, modifiedAt: new Date(2024, 6, 1).getTime() },
  ];
  const stats = createFindingsStats();
  addFindingsBatch(stats, rows);
  const summary = detachedFindingsSummary(stats, rows.length);
  const other = filterChartRows(rows, { mode: "type", key: "other" });
  expect(other?.length).toBe(summary?.other);
  expect(other?.[0]).toBe(rows[1]);
  expect(filterChartRows(rows, { mode: "size", key: "medium" })).toEqual([rows[1]]);
  expect(filterChartRows(rows, { mode: "size", key: "small" })).toEqual([rows[3]]);
  expect(filterChartRows(rows, { mode: "size", key: "unknown" })).toEqual([rows[2]]);
  expect(filterChartRows(rows, { mode: "year", key: "unknown" })).toEqual([rows[1]]);
  expect(filterChartRows(rows, { mode: "older", key: 2024 })).toEqual([rows[2]]);
  expect(filterChartRows(rows, { mode: "year", key: 2024 })).toEqual([rows[3]]);
  expect(parseChartFilter({ mode: "type", key: "/private" })).toBeNull();
  expect(parseChartFilter({ mode: "year", key: 2024, path: "/private" })).toBeNull();
  expect(parseChartFilter({ mode: "older", key: Infinity })).toBeNull();
});

test("folder groups use exact keys, deterministic ties and bounded remainder", () => {
  const rows = [
    { folderKey: "a", folderPath: "same" }, { folderKey: "b", folderPath: "same" },
    { folderKey: "b", folderPath: "same" }, { folderPath: "same" },
    ...Array.from({ length: 20 }, (_, i) => ({ folderKey: "z" + i, folderPath: "folder " + i })),
  ];
  const result = groupResultFolders(rows);
  expect(result?.groups.length).toBe(MAX_FOLDER_GROUPS);
  expect(result?.groups[0]).toEqual({ folderKey: "b", label: "same", count: 2 });
  expect(result?.groups[1]).toEqual({ folderKey: "a", label: "same", count: 1 });
  expect(result?.unknownCount).toBe(1);
  expect((result?.groups.reduce((sum, group) => sum + group.count, 0) ?? 0) + (result?.otherCount ?? 0) + (result?.unknownCount ?? 0)).toBe(rows.length);
  const many = Array.from({ length: 20_000 }, () => ({ folderKey: "one", folderPath: "test" }));
  expect(groupResultFolders(many)?.groups[0]?.count).toBe(20_000);
  expect(groupResultFolders([...many, {}])).toBeNull();
});


test("folder projection preserves counts and omits internal identifiers", () => {
  const summary = projectFolderSummary([{ folderKey: "private-a", folderPath: "same" }, { folderKey: "private-b", folderPath: "same" }, {}]);
  expect(summary).toEqual({ groups: [{ label: "same", count: 1 }, { label: "same", count: 1 }], otherCount: 0, unknownCount: 1 });
  expect(JSON.stringify(summary)).not.toContain("private");
  expect(validFolderSummary({ ...summary, groups: [{ label: "same", count: 2, folderKey: "private" }] }, 3)).toBe(false);
  expect(validFolderSummary(summary, 4)).toBe(false);
  expect(projectFolderSummary([{ folderKey: "a", folderPath: "😀".repeat(300) }])?.groups[0]?.label).toBe("😀".repeat(256));
});
