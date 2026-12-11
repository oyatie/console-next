// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { ImportDryRun, ReviewItem } from "../domain/contract";
import { initialPicks } from "../domain/steps";
import { ReviewResolve } from "./review-resolve";

beforeAll(() => loadCatalog("ko"));

test("an early hire explains the opening-date placement and preserved hire date", () => {
  const item: ReviewItem = {
    id: "early#workplace_not_open_on_date", reason: "workplace_not_open_on_date", blocking: false,
    sheet: "명부", row: 2, cell: "C2", field: "hire_date", value: "2020-01-01", rows: 1,
  };
  const dry = { rows: [{ source_key: "early", sheet: "명부", row: 2, name: "김승계", outcome: "insert", new_person: { hire_date: "2016-03-02" } }] } as ImportDryRun;
  const html = renderToStaticMarkup(<ReviewResolve item={item} dry={dry} picks={initialPicks()} busy={false} onResolve={() => undefined} onSheets={() => undefined} />);
  expect(html).toContain("김승계");
  expect(html).toContain("명부 시트 C2");
  expect(html).toContain("확인만");
  expect(html).toContain("사업장 배치는 2020-01-01부터 반영합니다. 입사일은 원본대로 유지합니다.");
  expect(html).not.toContain("<button");
});

test("an undated person's opening review names the opening day and no hire date", () => {
  const item: ReviewItem = {
    id: "late#workplace_not_open_on_date", reason: "workplace_not_open_on_date", blocking: false,
    sheet: "Roster", row: 2, field: "hire_date", value: "2027-01-20", rows: 1,
  };
  const dry = { rows: [{ source_key: "late", sheet: "Roster", row: 2, name: "Uma Undated", outcome: "insert", new_person: { hire_date: null } }] } as ImportDryRun;
  const html = renderToStaticMarkup(<ReviewResolve item={item} dry={dry} picks={initialPicks()} busy={false} onResolve={() => undefined} onSheets={() => undefined} />);
  expect(html).toContain(t("importReview.reason.workplace_not_open_on_date_undated"));
  expect(html).toContain(t("importReview.info.workplace_not_open_on_date_undated", { date: "2027-01-20" }));
  expect(html).not.toContain(t("import.target.hire_date"));
});
