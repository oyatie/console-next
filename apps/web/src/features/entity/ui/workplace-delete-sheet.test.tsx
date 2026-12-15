// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { Node, Place } from "../../../reference/org/domain/structure";
import { WorkplaceDeleteSheet } from "./workplace-delete-sheet";

vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, error: null, mutate: vi.fn() }) }));
vi.mock("../../../ui/sheet/sheet", () => ({
  Sheet: ({ children, consequence, actions }: { children: ReactNode; consequence: ReactNode; actions: ReactNode }) => <section>{children}<footer>{consequence}{actions}</footer></section>,
}));
beforeAll(() => loadCatalog("ko"));

const node: Node = { id: "wp-1", kind: "WORKPLACE", name: "Spare Site", children: [], headcount: 0, direct_headcount: 0, dispatched_headcount: 0, chips: [] };
const entity: Node = { ...node, id: "le-1", kind: "LEGAL_ENTITY", name: "Example Corp" };
const place: Place = { node, parent: entity, entity, workplace: node, path: [] };
const render = (setup: boolean) => renderToStaticMarkup(<WorkplaceDeleteSheet place={place} setup={setup} onClose={() => undefined} onDone={() => undefined} />);

test("in setup an unused workplace is deleted at once, with no reason asked", () => {
  const html = render(true);
  expect(html).not.toContain(t("orgStructure.wp.deleteWhyLabel"));
  expect(html).not.toContain("aria-disabled");
  expect(html).toContain(t("orgStructure.wp.deleteConsequence", { name: node.name, entity: entity.name }));
});

test("after go-live the delete still asks why", () => {
  const html = render(false);
  expect(html).toContain(t("orgStructure.wp.deleteWhyLabel"));
  expect(html).toContain('aria-disabled="true"');
});
