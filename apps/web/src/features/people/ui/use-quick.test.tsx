// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { Card } from "./use-card";
import { useQuick } from "./use-quick";

// The command lands at once, so one render reaches the receipt with its undo.
vi.mock("../../../lib/react/command", () => ({
  useCommand: (opts: { onSuccess: (out: { updated_at: string }, input: unknown) => void }) => ({
    mutate: (input: unknown) => opts.onSuccess({ updated_at: "2026-11-19T00:00:01Z" }, input), reset: () => {}, isPending: false, isError: false,
  }),
}));
beforeAll(() => loadCatalog("ko"));

function Receipt() {
  const quick = useQuick({ e: { id: "e1", updated_at: "2026-11-19T00:00:00Z" } } as Card);
  if (!quick.toast) quick.save("Phone", { phone: "010-0000-0001" }, { phone: "010-0000-0002" }, "2026-11-19T00:00:00Z");
  return quick.toast;
}

// The key cap inside the button is hidden from assistive technology, so the button names its chord itself.
test("the quick edit's undo announces its Command or Control+Z chord", () => {
  const html = renderToStaticMarkup(<Receipt />);
  expect(html).toContain(t("empCard.quick.undo"));
  expect(html).toMatch(/<button[^>]*aria-keyshortcuts="Meta\+Z Control\+Z"/);
});
