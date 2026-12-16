// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";

type End = components["schemas"]["OrgUnitEndOptions"];
type Heads = { head?: unknown; heads?: readonly unknown[] };

/**
 * Whether a setup delete applies at once, its receipt's undo the way back, rather than opening the department's end
 * sheet. Only a department the undo restores whole: nobody in it now or scheduled into it (the server counts both as
 * members), no sub-department (the sheet asks where they go), no head role (the undo records the primary head alone)
 * and no open change holding it.
 */
export const deletesAtOnce = (end: End, node: Heads) =>
  end.phase === "SETUP" && end.can_manage && end.members === 0 && end.units <= 1 && !end.held_by && !node.head && !node.heads?.length;
