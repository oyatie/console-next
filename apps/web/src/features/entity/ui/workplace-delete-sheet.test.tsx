// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { Node, Place } from "../../../reference/org/domain/structure";
import { entitiesRef } from "../../../reference/entity/api";
import { WorkplaceDeleteSheet } from "./workplace-delete-sheet";

let people: unknown = { people: 0, former_in_register: 0, scheduled_in: 0 };
let refused = false;
vi.mock("@tanstack/react-query", () => ({ useQuery: (q: unknown) => (q === entitiesRef ? { data: { items: [] } } : { data: refused ? undefined : people, isError: refused }) }));
// The command the sheet would send, run as the button would.
let send: (() => unknown) | undefined;
vi.mock("../../../lib/react/command", () => ({
  useCommand: (o: { run: (_: undefined, key: string) => unknown }) => ((send = () => o.run(undefined, "key")), { isPending: false, error: null, mutate: vi.fn() }),
}));
const { voidWorkplace, removePlace } = vi.hoisted(() => ({ voidWorkplace: vi.fn(), removePlace: vi.fn() }));
vi.mock("../api", () => ({ voidWorkplace }));
vi.mock("../../../reference/org/api", async (original) => ({ ...(await original<object>()), removePlace }));
vi.mock("../../../ui/sheet/sheet", () => ({
  Sheet: ({ children, consequence, actions }: { children: ReactNode; consequence: ReactNode; actions: ReactNode }) => <section>{children}<footer>{consequence}{actions}</footer></section>,
}));
beforeAll(() => loadCatalog("ko"));

const node: Node = { id: "wp-1", kind: "WORKPLACE", name: "Spare Site", children: [], headcount: 0, direct_headcount: 0, dispatched_headcount: 0, chips: [] };
const entity: Node = { ...node, id: "le-1", kind: "LEGAL_ENTITY", name: "Example Corp" };
const place: Place = { node, parent: entity, entity, workplace: node, path: [] };
const render = (setup: boolean) => renderToStaticMarkup(<WorkplaceDeleteSheet place={place} setup={setup} onClose={() => undefined} onDone={() => undefined} />);

test("in setup an unused workplace is deleted at once, with no reason asked, by the plain delete", () => {
  for (const read of ["empty", "refused"]) {
    people = { people: 0, former_in_register: 0, scheduled_in: 0 };
    refused = read === "refused";
    const html = render(true);
    expect(html, read).not.toContain(t("orgStructure.wp.deleteWhyLabel"));
    expect(html, read).not.toContain("aria-disabled");
    expect(html, read).toContain(t("orgStructure.wp.deleteConsequence", { name: node.name, entity: entity.name }));
    send?.();
    expect(voidWorkplace, read).toHaveBeenLastCalledWith("key", "wp-1");
    expect(removePlace, read).not.toHaveBeenCalled();
  }
  refused = false;
});

test("after go-live the delete still asks why", () => {
  const html = render(false);
  expect(html).toContain(t("orgStructure.wp.deleteWhyLabel"));
  expect(html).toContain('aria-disabled="true"');
});

test("in setup the people still placed there do not hold it: the sheet asks where they go", () => {
  people = { people: 2, former_in_register: 1, scheduled_in: 0 };
  const html = render(true);
  expect(html).toContain(t("crud.removal.label", { count: 2 }));
  expect(html).toContain(t("crud.removal.needed"));
  expect(html).toContain('aria-disabled="true"');
  expect(html).not.toContain(t("orgStructure.wp.deleteWhyLabel"));
  send?.();
  expect(removePlace).toHaveBeenLastCalledWith(expect.objectContaining({ workplace_id: "wp-1", people: 2 }));
});
