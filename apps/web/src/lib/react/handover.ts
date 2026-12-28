// SPDX-License-Identifier: LicenseRef-Proprietary
import { useSyncExternalStore } from "react";
import { session } from "@console/api";

const left = () => session.claims?.former_until ? "papers" : session.handover ? "handover" : undefined;
/** What is open to a signed-in person who has left: only their own papers, or the naming of the next holder of the ops account. */
export const useLeft = () => useSyncExternalStore(session.subscribe, left, left);

export const isOwnAccount = (id: string) => id === session.claims?.sub;
