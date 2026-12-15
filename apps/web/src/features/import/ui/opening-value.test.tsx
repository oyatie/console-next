// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { ImportDryRun, ReviewItem } from "../domain/contract";
import { initialPicks } from "../domain/steps";
import { fieldLabel, itemValue } from "../present";
import { ReviewResolve } from "./review-resolve";

vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: unknown }) => <span>{children as string}</span> }));
beforeAll(() => loadCatalog("ko"));

// The server sends the opening date as the item's value (the placement date); the file's hire date is what is shown.
const item: ReviewItem = {
  id: "k8#workplace_not_open_on_date", reason: "workplace_not_open_on_date", blocking: false, sheet: "Roster", row: 8, cell: "F8",
  field: "hire_date", value: "2020-03-02", rows: 1, candidates: [],
};
const dry = { rows: [{ source_key: "k8", sheet: "Roster", row: 8, name: "Synthetic", outcome: "insert", new_person: { hire_date: "2019-07-08" } }] } as unknown as ImportDryRun;

test("an opening-date item shows the file's hire date as its value and keeps the opening date for the placement", () => {
  expect(itemValue(item, dry.rows[0])).toBe("2019-07-08");
  const html = renderToStaticMarkup(<ReviewResolve item={item} dry={dry} picks={initialPicks()} busy={false} onResolve={() => undefined} onSheets={() => undefined} />);
  expect(html).toContain(t("importReview.valueOf", { field: fieldLabel("hire_date"), value: "2019-07-08" }));
  expect(html).toContain(t("importReview.info.workplace_not_open_on_date", { date: "2020-03-02" }));
});

test("any other item keeps its own value", () => {
  expect(itemValue({ ...item, reason: "company_unconfirmed", value: "Synthetic Label" }, dry.rows[0])).toBe("Synthetic Label");
});
