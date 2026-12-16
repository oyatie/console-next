// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useMemo, useState } from "react";
import { draftKey } from "../../../lib/react/draft-owner";
import { session } from "../api";
import { draftText, fromDraft, type Form, type Sheet } from "../domain/sheet-entry";

// The web sheet's draft in this tab, under the shared draft key of the tenant and account, so signing in as someone
// else clears it. It never holds a registration number, home address, personal email or note (domain/sheet-entry draftText).
const key = () => session.principal && draftKey(session.principal, "/people/import", "roster", "sheet");

function read(): string | null {
  try {
    const k = key();
    return k ? sessionStorage.getItem(k) : null;
  } catch {
    return null;
  }
}

/** Keeps the text, or removes the draft for an empty sheet ("[]") or null; false when this tab's storage refused. */
function write(text: string | null): boolean {
  try {
    const k = key();
    if (k && text && text !== "[]") sessionStorage.setItem(k, text);
    else if (k) sessionStorage.removeItem(k);
    return true;
  } catch {
    return false;
  }
}

/** Drops the draft once the people typed into the sheet are in. */
export const clearSheetDraft = () => write(null);

/** The sheet this tab kept, and whether the sheet on screen (the kept one until edited) is being kept. */
export function useSheetDraft(form: Form, sheet: Sheet | null) {
  const restored = useMemo(() => fromDraft(form, read()), [form]);
  const rows = (sheet ?? restored).rows;
  const [kept, setKept] = useState(true);
  useEffect(() => {
    // Written now, so a sheet left at once is still kept; the notice follows a tick later.
    const ok = write(draftText(form, rows));
    queueMicrotask(() => setKept(ok));
  }, [form, rows]);
  return { restored, kept };
}
