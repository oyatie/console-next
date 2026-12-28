// SPDX-License-Identifier: LicenseRef-Proprietary
import { useSyncExternalStore } from "react";
import { session } from "@console/api";

/** Until when somebody who has left may open their own papers (Unix seconds); absent for everybody else. */
export const useFormerUntil = () => useSyncExternalStore(session.subscribe, () => session.claims?.former_until);
