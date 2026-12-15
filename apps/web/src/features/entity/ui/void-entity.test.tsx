// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import type { LegalEntity } from "@console/api/pending";
import { loadCatalog, t } from "@console/i18n";
import { VoidEntity } from "./void-entity";

vi.mock("@tanstack/react-router", () => ({ useNavigate: () => vi.fn() }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, error: null, mutate: vi.fn() }) }));
vi.mock("../../../ui/dialog", () => ({ Dialog: ({ children }: { children: ReactNode }) => <section>{children}</section> }));
beforeAll(() => loadCatalog("ko"));

const e = { id: "le-1", current: { name: "Example Corp" }, workplaces: [], registrations: [] } as unknown as LegalEntity;
const render = (operating: boolean) => renderToStaticMarkup(<VoidEntity e={e} operating={operating} onClose={() => undefined} />);

test("in setup a legal entity is deleted with no reason asked", () => {
  const html = render(false);
  expect(html).not.toContain(t("entity.void.reason"));
  expect(html).not.toContain(t("entity.void.reasonNeeded"));
});

test("after go-live the delete still asks why", () => {
  const html = render(true);
  expect(html).toContain(t("entity.void.reason"));
  expect(html).toContain(t("entity.void.reasonNeeded"));
});
