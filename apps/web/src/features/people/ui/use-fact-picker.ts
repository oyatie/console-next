// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect } from "react";
import { fetched } from "../../../lib/react/fetched";

export const LaterPicker = fetched(() => import("../../../ui/server-picker/server-picker").then((m) => m.ServerPicker));

/** Asks for the picker's code once the page that may open it is drawn. */
export function useFactPicker(wanted: boolean) {
  useEffect(() => { if (wanted) void LaterPicker.fetch(); }, [wanted]);
}
