// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { LifecycleEvent } from "../api";
import { BulkRescind } from "./bulk-rescind";
import { RescindSheet } from "./lifecycle-rescind";

const ctx = vi.hoisted(() => ({ phase: "SETUP" }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { phase: ctx.phase, items: [] } }) }));
vi.mock("../../../lib/react/command", async (original) => ({
  ...await original<typeof import("../../../lib/react/command")>(),
  useCommand: () => ({ isPending: false, isError: false, reset: () => {}, mutate: () => {} }),
}));
vi.mock("../../../lib/reason-codes", () => ({ useNeedsNote: () => false }));
vi.mock("../../../reference/reason/ui/reason-code-field", () => ({ ReasonCodeField: ({ label }: { label: string }) => <span>{label}</span> }));
vi.mock("../../../ui/composer/composer", () => ({ Composer: ({ children }: { children: ReactNode }) => <>{children}</> }));
vi.mock("./use-lifecycle-draft", () => ({ useDraft: () => ({ draft: { voidCode: null, voidNote: "" }, set: () => {}, done: () => {} }) }));
vi.mock("../present", async (original) => ({ ...await original<typeof import("../present")>(), describeEvent: () => ({ title: "Sample event" }) }));
beforeAll(() => loadCatalog("ko"));

const x = { id: "x", employee_id: "e", event_type: "APPOINT", effective_date: "2026-12-01", created_by_name: "Sample Admin", created_at: "2026-12-01T00:00:00Z" } as unknown as LifecycleEvent;
const render = (phase: string) => {
  ctx.phase = phase;
  const d = { employee: { id: "e", name: "Sample Person", employee_number: "E-1" } } as never;
  return renderToStaticMarkup(<>
    <RescindSheet d={d} x={x} act="rescind" onClose={() => {}} onRecorded={() => {}} onOpen={() => {}} />
    <BulkRescind batches={[{ id: "b", count: 2 }]} onClose={() => {}} onDone={() => {}} />
  </>);
};

test("in setup a rescission asks no reason", () => {
  expect(render("SETUP")).not.toContain(t("lifecycle.rescind.reason"));
});

test("after go-live a rescission still asks the reason, one and many", () => {
  expect(render("OPERATING").split(t("lifecycle.rescind.reason"))).toHaveLength(3);
});
