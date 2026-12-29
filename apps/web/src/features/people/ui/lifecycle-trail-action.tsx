// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useState } from "react";
import { problemOf } from "../api";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { chunk } from "../../../lib/chunk-guard";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { closeLifecycleCase, LIFECYCLE_CASE_READS, type CaseItem } from "../api/lifecycle-trail";
import { lifecycleTrailError } from "../present";

const AttestSheet = lazy(() => chunk(import("./lifecycle-trail-attest")).then(m => ({ default: m.AttestSheet })));

export function CaseItemAction({ caseId, item, rowId }: { caseId: string; item: CaseItem; rowId: string }) {
  const [open, setOpen] = useState(false);
  if (!["OPEN", "BLOCKED", "PENDING_TRIGGER"].includes(item.status) || !item.owner_line || !item.completion_rule_ref) return null;
  const future = item.status === "PENDING_TRIGGER" || (item.opens_in_days !== null && item.opens_in_days > 0);
  return <><Button disabled={future} onClick={() => setOpen(true)}>{t("lifecycle.trail.attest")}</Button>
    <Suspense fallback={null}>{open && <AttestSheet caseId={caseId} item={item} rowId={rowId} onClose={() => setOpen(false)} />}</Suspense></>;
}


export function CaseCloseAction({ id, items }: { id: string; items: readonly CaseItem[] }) {
  const command = useCommand({ run: () => closeLifecycleCase(id), invalidates: LIFECYCLE_CASE_READS });
  const first = items.find(item => item.blocks_close && ["OPEN", "BLOCKED", "PENDING_TRIGGER"].includes(item.status));
  return <><CommandError error={command.error} own={lifecycleTrailError}>
    {problemOf(command.error)?.code === "lifecycle.refuse.close_blocked" && first && <Link to="." hash={`item-${first.id}`}>{t("lifecycle.trail.openBlocking")}</Link>}
  </CommandError><Button aria-disabled={command.isPending} onClick={() => { if (!command.isPending) command.mutate(); }}>{t("lifecycle.trail.close")}</Button></>;
}
