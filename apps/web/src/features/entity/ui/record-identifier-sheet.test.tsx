// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import type { LegalEntity } from "@console/api/pending";
import { loadCatalog, t } from "@console/i18n";
import { IdentifierSheet } from "./record-identifier-sheet";

vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { items: [] } }) }));
vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: ReactNode }) => <span>{children}</span> }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, error: null, mutate: vi.fn() }) }));
vi.mock("../../../ui/sheet/sheet", () => ({
  Sheet: ({ children, consequence, actions }: { children: ReactNode; consequence: ReactNode; actions: ReactNode }) => <section>{children}<footer>{consequence}{actions}</footer></section>,
}));
beforeAll(() => loadCatalog("ko"));

const e = {
  id: "le-1",
  current: { name: "Example Corp" },
  crn: { value: "0002110006241", display: "000211-0006241" },
  registrations: [{ id: "reg-1", brn: { value: "0008100009", display: "000-81-00009" }, holder_workplace_id: "wp-1" }],
  workplaces: [{ id: "wp-1", current: { name: "Head Office" }, insurance: [] }],
} as unknown as LegalEntity;
const render = (operating: boolean) => renderToStaticMarkup(<IdentifierSheet e={e} field="brn" registrationId="reg-1" operating={operating} onClose={() => undefined} />);

test("in setup a number is corrected with no reason or evidence asked", () => {
  const html = render(false);
  expect(html).not.toContain(t("entityRecord.id.reason"));
  expect(html).not.toContain(t("entityRecord.id.evidenceHint"));
});

test("after go-live a correction still asks its reason and evidence", () => {
  const html = render(true);
  expect(html).toContain(t("entityRecord.id.reason"));
  expect(html).toContain(t("entityRecord.id.evidenceHint"));
});
