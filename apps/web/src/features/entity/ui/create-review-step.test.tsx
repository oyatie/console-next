// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { emptyDraft } from "../domain/draft";
import { ReviewStep } from "./create-review-step";
import type { CreateState } from "./use-create";

const read = vi.hoisted(() => ({ data: undefined as unknown }));
vi.mock("@tanstack/react-query", async (original) => ({ ...await original<typeof import("@tanstack/react-query")>(), useQuery: () => read }));
beforeAll(() => loadCatalog("en"));

const c = { draft: { ...emptyDraft("entity"), bizKind: "CORPORATION", name: "Second Corp" }, registers: true, certGaps: [], doc: null } as unknown as CreateState;
const render = () => renderToStaticMarkup(<ReviewStep c={c} goTo={() => undefined} />);

test("the preview counts nobody and nothing until the company structure is there", () => {
  read.data = undefined;
  const waiting = render();
  expect(waiting).toContain("Second Corp");
  // The new company alone has nobody yet.
  expect(waiting.split(t("entityCreate.review.people", { count: 0 }))).toHaveLength(2);
  expect(waiting).not.toContain(t("entityCreate.review.rootCounts", { entities: 0, sites: 0, depts: 0 }));
  read.data = { entities: [{ id: "e1", kind: "LEGAL_ENTITY", name: "First Corp", headcount: 7, children: [] }] };
  const there = render();
  expect(there).toContain(t("entityCreate.review.people", { count: 7 }));
  expect(there).toContain(t("entityCreate.review.rootCounts", { entities: 1, sites: 0, depts: 0 }));
});
