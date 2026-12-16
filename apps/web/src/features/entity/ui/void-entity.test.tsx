// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import type { LegalEntity } from "@console/api/pending";
import { loadCatalog, t } from "@console/i18n";
import { entitiesRef } from "../../../reference/entity/api";
import { VoidEntity } from "./void-entity";

vi.mock("@tanstack/react-router", () => ({ useNavigate: () => vi.fn() }));
// The setup-removal read answers `people`; the entity list (the move targets) answers one other entity's workplace.
let people: unknown = { people: 0, former_in_register: 0, scheduled_in: 0 };
const other = { id: "le-2", current: { name: "Second Corp" }, workplaces: [{ id: "wp-9", current: { name: "Second Site" } }] };
vi.mock("@tanstack/react-query", () => ({ useQuery: (q: unknown) => ({ data: q === entitiesRef ? { items: [other] } : people }) }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, error: null, mutate: vi.fn() }) }));
vi.mock("../../../ui/dialog", () => ({ Dialog: ({ children }: { children: ReactNode }) => <section>{children}</section> }));
beforeAll(() => loadCatalog("ko"));

const e = { id: "le-1", current: { name: "Example Corp" }, workplaces: [], registrations: [] } as unknown as LegalEntity;
const render = (operating: boolean) => renderToStaticMarkup(<VoidEntity e={e} operating={operating} onClose={() => undefined} />);

test("in setup a legal entity nobody is placed in is deleted with no reason asked", () => {
  people = { people: 0, former_in_register: 0, scheduled_in: 0 };
  const html = render(false);
  expect(html).not.toContain(t("entity.void.reason"));
  expect(html).not.toContain(t("entity.void.reasonNeeded"));
  expect(html).not.toContain(t("crud.removal.needed"));
});

test("in setup its people move to another entity's workplace or have their registrations cancelled", () => {
  people = { people: 3, former_in_register: 0, scheduled_in: 0 };
  const html = render(false);
  expect(html).toContain(t("crud.removal.label", { count: 3 }));
  expect(html).toContain(t("crud.removal.move"));
  expect(html).toContain(t("crud.removal.cancel"));
  expect(html).toContain(t("crud.removal.needed"));
  expect(html).not.toContain(t("entity.void.reason"));
  // Another legal entity's workplace takes them: the move is offered, not refused as a group transfer.
  expect(html).not.toContain(t("crud.removal.nowhere"));
  expect(html).not.toContain(t("crud.removal.nowhereElse"));
});

test("after go-live the delete still asks why", () => {
  const html = render(true);
  expect(html).toContain(t("entity.void.reason"));
  expect(html).toContain(t("entity.void.reasonNeeded"));
});
