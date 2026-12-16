// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { ConsoleTopBar } from "./console-top-bar";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ to, children }: { to: string; children: ReactNode }) => <span data-to={to}>{children}</span>,
}));
// The entity switcher released, as in production.
vi.mock("../../lib/release-toggles", () => ({ useReleaseToggle: (name: string) => name === "entity-scope-switcher" }));
vi.mock("../../features/support-access/ui/support-access-status", () => ({ SupportAccessIndicator: () => null }));

beforeAll(() => loadCatalog("ko"));

const bar = (scopeLabel?: string) => renderToStaticMarkup(
  <QueryClientProvider client={new QueryClient()}>
    <ConsoleTopBar platform={false} restoring={false} defaultHref="/" navigationState="ready" navigationNotice={null}
      navItems={[]} displayName="Dana" onNavigate={() => {}} onSearch={() => {}} scopeLabel={scopeLabel} />
  </QueryClientProvider>,
);

test("a grant narrower than the tenant names its places in the bar, with the entity switcher released", () => {
  const html = bar("Garam Holdings");
  expect(html).toContain("Garam Holdings");
  expect(html).not.toContain(t("shell.scope.allEntities"));
});

test("a tenant-wide reader keeps the switcher's every-entity scope", () => {
  expect(bar()).toContain(t("shell.scope.allEntities"));
});
