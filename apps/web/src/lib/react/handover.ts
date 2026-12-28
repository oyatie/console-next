// SPDX-License-Identifier: LicenseRef-Proprietary
import { useSyncExternalStore } from "react";
import { session } from "@console/api";

const left = () => session.handover || !!session.claims?.former_until;
/** The signed-in person has left: only their own papers are open, or the naming of the next holder of the ops account. */
export const useLeft = () => useSyncExternalStore(session.subscribe, left, left);

export const isOwnAccount = (id: string) => id === session.claims?.sub;
