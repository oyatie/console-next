// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { locationConsentStatusQuery, type LocationConsentStatus } from "../api/location-consent";
import { LocationConsentPage } from "./location-consent-page";

vi.mock("@tanstack/react-router", async original => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  Link: ({ children }: { children: React.ReactNode }) => <span>{children}</span>,
}));

vi.mock("../../../experience/dom", async original => ({
  ...await original<typeof import("../../../experience/dom")>(),
  useActiveExperienceId: () => "console" as const,
}));

beforeAll(() => loadCatalog("ko"));

const unrecorded = { consent_id: "consent-1", user_id: "user-1", state: "NO_RECORD", may_collect: false } satisfies LocationConsentStatus;

async function render(status: LocationConsentStatus) {
  const client = new QueryClient();
  await client.fetchQuery({ ...locationConsentStatusQuery, queryFn: async () => status });
  return renderToStaticMarkup(<QueryClientProvider client={client}><LocationConsentPage /></QueryClientProvider>);
}

// Consent is one record per person and a first grant is recorded at the account's workplace.
test("an account with no workplace sees its consent state and why it cannot grant, with no grant button", async () => {
  const html = await render(unrecorded);
  expect(html).toContain(t("account.location.state.NO_RECORD"));
  expect(html).not.toContain(t("account.location.grant"));
  expect(html).toContain(t("account.location.noWorkplace"));
});

test("an account with a workplace is offered the grant", async () => {
  const html = await render({ ...unrecorded, branch_id: "branch-1" });
  expect(html).toContain(t("account.location.grant"));
  expect(html).not.toContain(t("account.location.noWorkplace"));
});
