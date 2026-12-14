// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { DateRangePicker } from "./date-range-picker";
import {
  isReversedDateRange,
  isValidDateRange,
  rangePresetDisabled,
  rangePresetMatches,
} from "./date-range-utils";

beforeAll(() => loadCatalog("ko"));

test("renders explicit start and end labels wired to DateInput controls with no native type=date", () => {
  const html = renderToStaticMarkup(
    <DateRangePicker
      label="Period"
      startLabel="Start date"
      endLabel="End date"
      required
      today="2026-10-15"
      value={{ start: "2026-10-01", end: "2026-10-31" }}
      onChange={() => undefined}
    />,
  );
  expect(html).not.toContain('type="date"');
  expect(html).toContain("<fieldset");
  expect(html).toContain("<legend");
  expect(html).toContain("Start date");
  expect(html).toContain("End date");
  expect(html).toContain("2026. 10. 01.");
  expect(html).toContain("2026. 10. 31.");
  expect(html).not.toContain('role="alert"');
});

test("flags reversed ranges where end precedes start with role=alert and aria-invalid", () => {
  const html = renderToStaticMarkup(
    <DateRangePicker
      label="Period"
      startLabel="Start"
      endLabel="End"
      required
      today="2026-10-15"
      value={{ start: "2026-10-20", end: "2026-10-10" }}
      onChange={() => undefined}
    />,
  );
  expect(html).toContain('role="alert"');
  expect(html).toContain(t("uiDate.outOfRange"));
  expect(html).toContain('aria-invalid="true"');
});

test("renders quick presets with aria-pressed and disables out-of-bounds presets", () => {
  const html = renderToStaticMarkup(
    <DateRangePicker
      label="Review period"
      startLabel="From"
      endLabel="To"
      required={null}
      today="2026-10-15"
      min="2026-10-01"
      max="2026-10-31"
      value={{ start: "2026-10-01", end: "2026-10-15" }}
      onChange={() => undefined}
      presets={[
        { id: "first-half", label: "First half", range: { start: "2026-10-01", end: "2026-10-15" } },
        { id: "past", label: "September", range: { start: "2026-09-01", end: "2026-09-30" } },
      ]}
    />,
  );
  expect(html).toContain('aria-pressed="true"');
  expect(html).toContain('aria-disabled="true"');
});

test("pure date range validation utilities check ordering, bounds, and preset matching", () => {
  expect(isReversedDateRange({ start: "2026-10-20", end: "2026-10-10" })).toBe(true);
  expect(isReversedDateRange({ start: "2026-10-10", end: "2026-10-10" })).toBe(false);
  expect(isValidDateRange({ start: "2026-10-01", end: "2026-10-31" }, { min: "2026-10-01", max: "2026-10-31" })).toBe(true);
  expect(isValidDateRange({ start: "2026-09-30", end: "2026-10-31" }, { min: "2026-10-01" })).toBe(false);
  expect(rangePresetMatches({ start: "2026-10-01", end: "2026-10-31" }, { start: "2026-10-01", end: "2026-10-31" })).toBe(true);
  expect(rangePresetDisabled({ label: "Blocked", range: { start: "2026-10-01", end: "2026-10-31" }, disabledReason: "Closed" })).toBe(true);
});
