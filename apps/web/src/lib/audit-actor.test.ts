// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { expect, it } from "vitest";
import { auditActor } from "./audit-actor";

it("names nobody once the row was emptied, not even by the account that is left", () => {
  const emptied_at = "2026-12-28T00:00:00Z";
  expect(auditActor({ emptied_at: null }, "Morgan Lee")).toBe("Morgan Lee");
  expect(auditActor({ actor_erased: true }, "")).toBe(t("audit.actorErased"));
  expect(auditActor({ emptied_at }, "0b1f")).toBe(t("audit.actorEmptied"));
  expect(auditActor({ emptied_at, actor_erased: true }, "")).toBe(t("audit.actorEmptied"));
});
