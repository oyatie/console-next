// SPDX-License-Identifier: LicenseRef-Proprietary
import { useSyncExternalStore } from "react";
import { session } from "@console/api";

/** The signed-in person has left and only names the next holder of the ops account. */
export const useHandover = () => useSyncExternalStore(session.subscribe, () => session.handover);

export const isOwnAccount = (id: string) => id === session.claims?.sub;
