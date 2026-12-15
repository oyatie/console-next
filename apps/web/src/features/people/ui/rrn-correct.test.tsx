// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import { RrnCorrectSheet } from "./rrn-correct";

const tenant = vi.hoisted(() => ({ phase: "SETUP" }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { phase: tenant.phase } }) }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, isError: false, error: null, mutate: vi.fn(), reset: vi.fn() }) }));
vi.mock("../../../ui/composer/composer", () => ({
  Composer: ({ children, title, consequence }: { children: ReactNode; title: string; consequence: ReactNode }) => <section><h2>{title}</h2>{children}<footer>{consequence}</footer></section>,
}));
beforeAll(() => loadCatalog("ko"));

const sheet = (phase: string) => {
  tenant.phase = phase;
  return renderToStaticMarkup(<RrnCorrectSheet employeeId="employee-1" who="Synthetic Person" onClose={() => {}} />);
};

test("in setup a number is corrected with nothing else asked", () => {
  const html = sheet("SETUP");
  expect(html).toContain(t("empCard.rrn.correctTitle"));
  expect(html).not.toContain(t("empFix.why"));
});

test("after go-live the correction says why", () => {
  const html = sheet("OPERATING");
  expect(html).toContain(t("empFix.why"));
  expect(html).toContain(t("empFix.reason.INPUT_ERROR"));
});
