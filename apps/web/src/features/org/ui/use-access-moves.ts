// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useCommand } from "../../../lib/react/command";
import { accessStateText, accessSummary } from "../../../reference/org/domain/access-moves";
import { accessMovesQuery, assertPasskey, chooseAccess } from "../api";
import type { GrantChoice } from "../domain/dissolve-plan";
import type { AccessRow } from "./access-choices";

/** What becomes of the access on the departments one change closes, and the choices its reader may make now. `draft`: it was not sent yet. */
export function useAccessMoves(id: string, { onKept, draft = false, enabled = true }: { onKept?: () => void; draft?: boolean; enabled?: boolean }) {
  const q = useQuery({ ...accessMovesQuery(id), enabled });
  const moves = q.data?.moves ?? [];
  const units = new Set(moves.map((m) => m.unitId)).size;
  const [picked, setPicked] = useState<ReadonlyMap<string, GrantChoice>>(new Map());
  const chosenIn = (states: readonly string[]) => new Map(moves.filter((m) => states.includes(m.state)).map((m): [string, GrantChoice] => [m.grantId, m.to ? "rescope" : "end"]));
  // A choice made elsewhere stays pressed until another is picked here. A proposal is pressed too, and once sent it is decided by keeping it.
  const kept = chosenIn(draft ? ["MOVES", "ENDS", "ASKED"] : ["MOVES", "ENDS"]);
  const pressed = new Map([...chosenIn(["ASKED"]), ...picked]);
  const place = (m: (typeof moves)[number]) => m.to ?? m.suggested;
  const rows = moves.map((m): AccessRow => ({
    id: m.grantId, name: m.accountName, role: m.roleName, unit: units > 1 ? m.unitName : undefined,
    // The buttons already say what was chosen, or that nothing was.
    state: m.mayChoose && ["MOVES", "ENDS", "UNDECIDED"].includes(m.state) ? undefined : accessStateText({ state: m.state, code: m.code, to: m.to?.name }), open: m.mayChoose, ended: m.state === "NOT_MOVED", to: place(m)?.name,
  }));
  const chosen = moves.filter((m) => m.mayChoose && pressed.has(m.grantId) && pressed.get(m.grantId) !== kept.get(m.grantId));
  const keep = useCommand({
    run: async () => chooseAccess(id, {
      moves: chosen.map((m) => {
        const to = pressed.get(m.grantId) === "rescope" ? place(m) : undefined;
        return { grantId: m.grantId, to: to ? { kind: to.kind, nodeId: to.nodeId } : null };
      }),
      step_up: await assertPasskey(),
    }),
    invalidates: ["/api/v1/org-changes", "/api/v1/me/action-inbox", "/api/v1/approvals", "/api/v1/access"],
    onSuccess: () => { setPicked(new Map()); onKept?.(); },
  });
  return { q, rows, picked: new Map([...kept, ...pressed]), pick: (grant: string, c: GrantChoice) => setPicked((x) => new Map(x).set(grant, c)), ready: chosen.length > 0, open: moves.some((m) => m.mayChoose), keep, summary: accessSummary(moves) };
}
