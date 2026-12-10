// SPDX-License-Identifier: LicenseRef-Proprietary
import { draftKey } from "../../../lib/react/draft-owner";
import { session } from "../api";

// The web sheet's draft in this tab, under the shared draft key of the tenant and account, so signing in as someone
// else clears it. It never holds a registration number (domain/sheet-entry draftText).
const key = () => session.principal && draftKey(session.principal, "/people/import", "roster", "sheet");

export const sheetDraft = {
  read(): string | null {
    try {
      const k = key();
      return k ? sessionStorage.getItem(k) : null;
    } catch {
      return null;
    }
  },
  /** An empty sheet ("[]") or null removes the draft. */
  write(text: string | null) {
    try {
      const k = key();
      if (!k) return;
      if (text && text !== "[]") sessionStorage.setItem(k, text);
      else sessionStorage.removeItem(k);
    } catch {
      // Storage blocked (a private window): the sheet lasts while the tab is open.
    }
  },
};
