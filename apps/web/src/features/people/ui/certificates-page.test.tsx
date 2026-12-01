// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { myAccessQuery } from "../../../reference/authz/api";
import { certificatesQuery } from "../api/certificates";
import { CertificatesPage } from "./certificates-page";

const at = vi.hoisted(() => ({ hash: "" }));

vi.mock("@tanstack/react-router", async original => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  getRouteApi: () => ({ useSearch: () => ({ employee: "emp-1" }) }),
  useLocation: () => at.hash,
  useNavigate: () => () => {},
  Link: ({ children }: { children: React.ReactNode }) => <span>{children}</span>,
}));

vi.mock("../../../experience/dom", async original => ({
  ...await original<typeof import("../../../experience/dom")>(),
  useActiveExperienceId: () => "console" as const,
}));

beforeAll(() => loadCatalog("ko"));

const certificate = { id: "cert-1", certificate_no: "C-2026-0001", name: "Synthetic person", kind: "EMPLOYMENT", issued_at: "2026-10-26T09:00:00Z", voided_at: null };

// The person card reads one person's certificates as a plain list; the register pages the same list, so a shared
// cache entry would hand the register a page it cannot read.
test("the register opens after the person card has read the same person's certificates", async () => {
  const client = new QueryClient();
  await client.fetchQuery({ ...certificatesQuery("emp-1"), queryFn: async () => ({ items: [certificate], next_cursor: null }) });
  const html = renderToStaticMarkup(<QueryClientProvider client={client}><CertificatesPage /></QueryClientProvider>);
  expect(html).toContain(t("empDoc.certificate.register"));
});

// The settings sheet opens over the register. While its reads are out, a placeholder drawn in the register's own flow
// pushed the list down, and pulled it back up under the pointer once the reads landed.
test("the settings sheet's reads draw nothing in the register while they are out", async () => {
  const client = new QueryClient();
  await client.fetchQuery({ ...certificatesQuery("emp-1"), queryFn: async () => ({ items: [certificate], next_cursor: null }) });
  await client.fetchQuery({ ...myAccessQuery, queryFn: async () => ({ entries: [], decisions: { certificate_settings_manage: true } }) });
  const page = () => renderToStaticMarkup(<QueryClientProvider client={client}><CertificatesPage /></QueryClientProvider>);
  const closed = page();
  at.hash = "certificate-settings";
  try {
    expect(page()).toBe(closed);
  } finally {
    at.hash = "";
  }
});
