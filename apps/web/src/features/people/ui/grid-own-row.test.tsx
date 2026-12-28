// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { refusedText } from "../present";
import { GridDone } from "./grid-done";
import { GridPreview } from "./grid-preview";

vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: React.ReactNode }) => <>{children}</> }));
beforeAll(() => loadCatalog("ko"));

const HELD = { employee_id: "me", name: null, employee_number: null, outcome: "REFUSED", code: "own_record_forbidden", refusals: [{ field: null, code: "own_record_forbidden", message: "" }], fields: [] };
const STALE = { ...HELD, employee_id: "other", code: "stale_record", refusals: [{ field: null, code: "stale_record", message: "" }] };
const check = (...rows: unknown[]) =>
  renderToStaticMarkup(
    <GridPreview preview={{ rows, step_up_required: false } as unknown as Parameters<typeof GridPreview>[0]["preview"]} columns={[]} label={(k) => k} show={(_, raw) => raw ?? ""}
      who={(id) => ({ number: "E-1", name: id })} reason={null} onReason={() => undefined} memo="" onMemo={() => undefined} tried={false} />,
  );
const done = (...rows: unknown[]) =>
  renderToStaticMarkup(
    <GridDone result={{ rows, counts: { change: 1, pending: 0, refused: rows.length } } as unknown as Parameters<typeof GridDone>[0]["result"]} cells={1} now={1} reason="" left={0} held={0} onFix={() => undefined} />,
  );

test("the check names the editor's own row as held for somebody else, not as an error", () => {
  const shown = check(HELD, STALE);
  expect(shown).toContain(`>${t("importChanges.ownRecord")}<`);
  expect(shown).toContain(t("bulkGrid.preview.rowsFilter.refused", { n: 1 }));
  expect(shown).toContain(`${t("bulkGrid.wholeRow")} · ${refusedText("stale_record")}`);
});

test("the receipt says that the own row is still to be done by somebody else", () => {
  expect(done(HELD)).toContain(t("importChanges.ownRecord"));
  expect(done(HELD)).not.toContain(t("bulkGrid.done.nextNone"));
  expect(done()).toContain(t("bulkGrid.done.nextNone"));
});
