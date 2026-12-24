import { useCallback, useState, type ReactNode } from "react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { focusSoon } from "../../../lib/react/announce";
import { actor, APPROVAL_ROLE, label } from "../../../lib/labels";
import { approvedNote, type Found } from "../../../reference/org/domain/found";
import { noteChange } from "../../../reference/org/ui/use-change-note";
import type { Elsewhere } from "../api";

type Detail = components["schemas"]["OrgChangeDetail"];

/**
 * The record's one receipt: what the last command recorded, its follow-up links, and `hold` while the
 * viewer should read it before the next decision re-arms (a decision bar never re-appears under a click). `found`: what
 * the check of a change just submitted informs of.
 */
export type Note = { message: string; tone?: "ok" | "warn" | "danger"; actions?: ReactNode; hold?: boolean; found?: Found };

export function useNote() {
  const [note, setNote] = useState<Note>();
  const show = useCallback((n: Note) => {
    setNote(n);
    focusSoon("change-receipt");
  }, []);
  const clear = useCallback(() => setNote(undefined), []);
  return { note, show, clear };
}

/** The receipt when someone else did it first: who and when, never a generic error (3.7). */
export const elsewhereNote = (e: Elsewhere): Note => ({ message: t("live.notice.done_elsewhere", { actor: actor(e.name), time: fmtDateTime(e.at) }) });

/** The last approval from the inbox takes the row with it, so what its check found stands in a receipt there. */
export function noteApproved(d: Detail, now: Detail) {
  if (now.status !== "APPROVED") return;
  const role = label(APPROVAL_ROLE, d.approvalSteps.find((s) => s.decision === "PENDING")?.roleKey ?? "");
  noteChange({ id: d.id, code: d.code, on: "inbox", ...approvedNote(d, t("org.change.decided.APPROVED", { role }), now) });
}
