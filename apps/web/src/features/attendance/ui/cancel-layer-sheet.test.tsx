// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { ApiError, type Layer } from "../api";
import { refusalText } from "../present";
import { CancelLayerSheet } from "./cancel-layer-sheet";

const refused = vi.hoisted(() => ({ code: "" }));
vi.mock("../../../lib/react/command", async (original) => ({
  ...(await original<object>()),
  useCommand: () => ({ error: new ApiError(409, refused.code, ""), isPending: false }),
}));
vi.mock("../../../ui/sheet/sheet", () => ({ Sheet: ({ notice }: { notice: ReactNode }) => <div>{notice}</div> }));

beforeAll(() => loadCatalog("ko"));

const layer = { id: "layer", scope_name: "Night Crew", pattern_name: "Nights", effective_from: "2026-12-01" } as Layer;

test("a schedule of a closed month says how to cancel it, not where to move its start", () => {
  const shown = (code: string) => {
    refused.code = code;
    return renderToStaticMarkup(<CancelLayerSheet layer={layer} onClose={() => {}} onCancelled={() => {}} />);
  };
  expect(shown("schedule_month_closed")).toContain(t("attendanceSchedule.cancel.monthClosed"));
  expect(shown("schedule_layer_in_effect")).toContain(refusalText("schedule_layer_in_effect")!);
});
