// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { SettingEntry } from "../domain/catalog";
import { PolicyEditSheet } from "./policy-edit-sheet";

const tenant = vi.hoisted(() => ({ phase: "SETUP" }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { phase: tenant.phase, items: [] } }) }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, error: null, mutate: vi.fn() }) }));
vi.mock("../../../lib/reason-codes", () => ({ useNeedsNote: () => false }));
vi.mock("../../../reference/reason/ui/reason-code-field", () => ({ ReasonCodeField: ({ label }: { label: string }) => <fieldset>{label}</fieldset> }));
vi.mock("../../../ui/composer/composer", () => ({
  Composer: ({ children, blocked }: { children: ReactNode; blocked?: { reason: string } }) => <section>{children}<footer>{blocked?.reason}</footer></section>,
}));
beforeAll(() => loadCatalog("ko"));
beforeEach(() => { tenant.phase = "SETUP"; });

const entry = { key: "approval.delegation.max_days", kind: { type: "int", min: 1, max: 90 }, value: 30, version: null, scheduled: [] } as unknown as SettingEntry;
const render = () => renderToStaticMarkup(<PolicyEditSheet entry={entry} onClose={() => undefined} />);

test("in setup a setting changes with no reason asked", () => {
  const html = render();
  expect(html).not.toContain(t("settingsHub.experience.reason"));
});

test("after go-live the change still asks why", () => {
  tenant.phase = "OPERATING";
  expect(render()).toContain(t("settingsHub.experience.reason"));
});
