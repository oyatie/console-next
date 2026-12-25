// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect } from "react";
import { fetched } from "../../../lib/react/fetched";

export const AppointmentsContent = fetched(() => import("./appointments-content").then(m => m.AppointmentsContent));

/** The composer the picked people open, on the appointments tab: fetched while they are picked, so it is drawn with the press. */
export function useBulkComposer(picking: boolean) {
  useEffect(() => {
    if (picking) void AppointmentsContent.fetch();
  }, [picking]);
}
