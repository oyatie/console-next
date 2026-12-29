// SPDX-License-Identifier: LicenseRef-Proprietary
// What the server says its reader may do with a record of the chart. On its own: the search asks only this.
import type { StructureNode as Node } from "@console/api/pending";

/** Whether the reader may change `n` at all, directly or by proposing it; yes where the server does not say. */
export const changeable = (n: Node) => n.can_manage !== false || n.can_propose === true;
/** The reader may propose its changes only: its code, its head and its deletion are direct changes. */
export const byProposal = (n: Node) => n.can_manage === false && n.can_propose === true;
