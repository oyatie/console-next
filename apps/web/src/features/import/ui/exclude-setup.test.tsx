// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { ImportRow, ReviewItem } from "../domain/contract";
import type { Picks } from "../domain/steps";
import { ExcludeRow } from "./resolve-controls";

let phase = "SETUP";
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { phase, items: [] }, isPending: false }) }));
beforeAll(() => loadCatalog("en"));

const row = { sheet: "People", row: 4, source_key: "People:4" } as ImportRow;
const item = { reason: "identity_number_required" } as ReviewItem;
const picks = { exclusions: {}, group_exclusions: {} } as unknown as Picks;
const render = () => renderToStaticMarkup(<ExcludeRow item={item} row={row} picks={picks} busy={false} onResolve={() => undefined} />);

test("in setup a row is left out with no reason asked", () => {
  phase = "SETUP";
  const html = render();
  expect(html).not.toContain(t("import.decide.reason", { sheet: "People", row: 4 }));
  expect(html).not.toContain(t("importReview.exclude.needReason"));
});

test("after go-live leaving a row out still asks why", () => {
  phase = "OPERATING";
  const html = render();
  expect(html).toContain(t("import.decide.reason", { sheet: "People", row: 4 }));
});
