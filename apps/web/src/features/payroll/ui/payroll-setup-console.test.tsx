// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { PayrollSetupConsole } from "./payroll-setup-console";

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => vi.fn(),
  Link: ({ children, to }: { children: ReactNode; to: string }) => <span data-href={to}>{children}</span>,
}));
vi.mock("@tanstack/react-query", () => ({
  useQuery: () => ({ isPending: false, isSuccess: true, error: null, data: { items: [], legal_entities: [] }, refetch: vi.fn() }),
}));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ mutate: vi.fn(), error: null, isPending: false }) }));

beforeAll(() => loadCatalog("ko"));

// A pay group belongs to one legal entity: with none, the screen points at registering one.
test("with no legal entity, pay group setup links to registering one", () => {
  const html = renderToStaticMarkup(<PayrollSetupConsole />);
  expect(html).toContain(t("payroll.setup.noEntities"));
  expect(html).toContain(`data-href="/org/entities/new"`);
  expect(html).toContain(t("payroll.setup.addEntity"));
});
