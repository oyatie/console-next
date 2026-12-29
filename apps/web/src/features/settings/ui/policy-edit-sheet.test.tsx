// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { SettingEntry } from "../domain/catalog";
import { PolicyEditSheet } from "./policy-edit-sheet";

beforeAll(() => loadCatalog("ko"));
const read = vi.hoisted(() => ({ phase: "SETUP" }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { phase: read.phase, items: [] } }) }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, error: null, mutate: vi.fn() }) }));
vi.mock("../../../ui/composer/composer", () => ({ Composer: (p: { children?: ReactNode }) => <>{p.children}</> }));
const entry = { key: "approval.delegation.max_days", value: 30, version: null, scheduled: [], kind: { type: "int", min: 1, max: 365 } } as unknown as SettingEntry;

function render(phase: string) {
  read.phase = phase;
  return renderToStaticMarkup(<PolicyEditSheet entry={entry} onClose={() => {}} />);
}

test("in setup a policy change applies now, so the sheet asks no date", () => {
  expect(render("SETUP")).not.toContain(t("settingsHub.policy.effectiveFrom"));
});

test("after go-live the sheet still takes a date", () => {
  expect(render("OPERATING")).toContain(t("settingsHub.policy.effectiveFrom"));
});
