// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { ApiError } from "../../../reference/authz/api";
import { loadCatalog, t } from "@console/i18n";
import { ChunksLeft } from "./chunks-left";

beforeAll(() => loadCatalog("ko"));

const lost = { items: Array.from({ length: 500 }), error: new TypeError("Failed to fetch") };
const refused = { items: Array.from({ length: 500 }), error: new ApiError(422, "bulk_lifecycle_refused", "refused") };
const html = (p: Parameters<typeof ChunksLeft>[0]) => renderToStaticMarkup(<ChunksLeft {...p} />);

test("a send that stopped at its only request shows nothing: the screen's own refusal or check says it", () => {
  expect(html({ done: 0, failed: lost, unsent: 0, busy: false, onResume: () => {} })).toBe("");
  expect(html({ done: 500, failed: null, unsent: 0, busy: false })).toBe("");
});

test("a request with no answer part way: what went, what is unknown and what was not sent, and only the check, no undo", () => {
  const out = html({ done: 500, failed: lost, unsent: 29, busy: false, onResume: () => {}, onUndo: () => {} });
  expect(out).toContain(t("bulk.chunks.unknown", { done: 500, unknown: 500, unsent: 29 }));
  expect(out).toContain(t("bulk.chunks.resume", { count: 529 }));
  expect(out).not.toContain(t("bulk.rescind.open", { count: 500 }));
  expect(out).toContain('role="alert"');
});

test("a refusal part way names who was not sent, and offers to undo what went, never nothing", () => {
  const out = html({ done: 500, failed: refused, unsent: 29, busy: false, onResume: () => {}, onUndo: () => {} });
  expect(out).toContain(t("bulk.chunks.stopped", { done: 500, left: 529 }));
  expect(out).toContain(t("bulk.chunks.sendRest", { count: 529 }));
  expect(out).toContain(t("bulk.rescind.open", { count: 500 }));
  expect(html({ done: 0, failed: refused, unsent: 29, busy: false, onUndo: () => {} })).not.toContain(t("bulk.rescind.open", { count: 0 }));
});
