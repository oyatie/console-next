// SPDX-License-Identifier: LicenseRef-Proprietary
import { createContext, useContext } from "react";

/** The structure page shares the chart's existing server-derived draft decision. */
export const UnitEdit = createContext<boolean | undefined>(undefined);
export function useUnitEdit(setup: boolean, readOnly = false) {
  const decision = useContext(UnitEdit);
  return !readOnly && (decision ?? setup);
}

/**
 * In setup the structure page's department delete: at once through the setup batch its receipt undoes when the undo
 * restores it whole (domain/setup-delete), else its end sheet. Panels and the chart's gestures end a department here.
 */
export const SetupDelete = createContext<((id: string) => void) | undefined>(undefined);
