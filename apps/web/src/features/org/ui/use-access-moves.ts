// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useCommand } from "../../../lib/react/command";
import { accessStateText, accessSummary } from "../../../reference/org/domain/access-moves";
import { accessMovesQuery, assertPasskey, chooseAccess } from "../api";
import type { GrantChoice } from "../domain/dissolve-plan";
import type { AccessRow } from "./access-choices";

/** What becomes of the access on the departments one change closes, and the choices its reader may make now. */
export function useAccessMoves(id: string, onKept?: () => void, enabled = true) {
  const q = useQuery({ ...accessMovesQuery(id), enabled });
  const moves = q.data?.moves ?? [];
  const units = new Set(moves.map((m) => m.unitId)).size;
  const [picked, setPicked] = useState<ReadonlyMap<string, GrantChoice>>(new Map());
  // A choice made elsewhere stays pressed until another is picked here.
  const kept = new Map(moves.flatMap((m): [string, GrantChoice][] => m.state === "MOVES" ? [[m.grantId, "rescope"]] : m.state === "ENDS" ? [[m.grantId, "end"]] : []));
  const place = (m: (typeof moves)[number]) => m.to ?? m.suggested;
  const rows = moves.map((m): AccessRow => ({
    id: m.grantId, name: m.accountName, role: m.roleName, unit: units > 1 ? m.unitName : undefined,
    // The buttons already say what was chosen, or that nothing was.
    state: m.mayChoose && (kept.has(m.grantId) || m.state === "UNDECIDED") ? undefined : accessStateText({ state: m.state, code: m.code, to: m.to?.name }), open: m.mayChoose, ended: m.state === "NOT_MOVED", to: place(m)?.name,
  }));
  const chosen = moves.filter((m) => m.mayChoose && picked.has(m.grantId) && picked.get(m.grantId) !== kept.get(m.grantId));
  const keep = useCommand({
    run: async () => chooseAccess(id, {
      moves: chosen.map((m) => {
        const to = picked.get(m.grantId) === "rescope" ? place(m) : undefined;
        return { grantId: m.grantId, to: to ? { kind: to.kind, nodeId: to.nodeId } : null };
      }),
      step_up: await assertPasskey(),
    }),
    invalidates: ["/api/v1/org-changes", "/api/v1/me/action-inbox", "/api/v1/approvals", "/api/v1/access"],
    onSuccess: () => { setPicked(new Map()); onKept?.(); },
  });
  return { q, rows, picked: new Map([...kept, ...picked]), pick: (grant: string, c: GrantChoice) => setPicked((x) => new Map(x).set(grant, c)), ready: chosen.length > 0, open: moves.some((m) => m.mayChoose), keep, summary: accessSummary(moves) };
}
