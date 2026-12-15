// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { IdentitySheet } from "./identity-sheet";

const tenant = vi.hoisted(() => ({ phase: "SETUP" }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { phase: tenant.phase, items: [] }, isPending: false }) }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, isError: false, error: null, mutate: vi.fn(), reset: vi.fn() }) }));
vi.mock("./binding-evidence", () => ({ BindingEvidence: () => null }));
vi.mock("../../../ui/composer/composer", () => ({ Composer: ({ children }: { children: ReactNode }) => <section>{children}</section> }));
beforeAll(() => loadCatalog("ko"));
beforeEach(() => { tenant.phase = "SETUP"; });

const d = { employee: { id: "emp-1", name: "Sample Person", employee_number: "E-1", org_unit: null, hire_date: null } } as unknown as Parameters<typeof IdentitySheet>[0]["d"];
const render = () => renderToStaticMarkup(<IdentitySheet d={d} onClose={() => undefined} onDone={() => undefined} />);
const reasonHint = () => t("lifecycle.reason.count", { count: 0, max: 100 });

test("in setup an identity review asks no reason and promises no passkey", () => {
  const html = render();
  expect(html).not.toContain(reasonHint());
  expect(html).toContain(t("identity.same.noteSetup"));
});

test("after go-live it still asks why and says the passkey", () => {
  tenant.phase = "OPERATING";
  const html = render();
  expect(html).toContain(reasonHint());
  expect(html).toContain(t("identity.same.note"));
});
