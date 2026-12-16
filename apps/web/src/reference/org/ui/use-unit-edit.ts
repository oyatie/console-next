// SPDX-License-Identifier: LicenseRef-Proprietary
import { createContext, useContext } from "react";

/** The structure page shares the chart's existing server-derived draft decision. */
export const UnitEdit = createContext<boolean | undefined>(undefined);
export function useUnitEdit(setup: boolean, readOnly = false) {
  const decision = useContext(UnitEdit);
  return !readOnly && (decision ?? setup);
}

/**
 * In setup the structure page deletes a department nobody is in at once, through the setup batch its receipt undoes; a
 * panel that finds it ends such a department here rather than through a sheet.
 */
export const SetupDelete = createContext<((id: string) => void) | undefined>(undefined);
