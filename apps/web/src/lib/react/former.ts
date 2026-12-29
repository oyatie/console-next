// SPDX-License-Identifier: LicenseRef-Proprietary
import { useSyncExternalStore } from "react";
import { session } from "@console/api";

const until = () => session.claims?.former_until;
/** Until when somebody who has left may open their own papers (Unix seconds); absent for everybody else. */
export const useFormerUntil = () => useSyncExternalStore(session.subscribe, until, until);
