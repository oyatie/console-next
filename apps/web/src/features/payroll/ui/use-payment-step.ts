// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useSettled } from "../../../lib/react/settled";
import { AFTER_DISBURSEMENT, type DisbursementStatus } from "../domain/disbursement";
import { isTransitionRefused } from "../present";

/**
 * The payment steps on offer and the one chosen; none on a paid run. A state recorded by somebody else changes them only
 * after a refusal has said so, and then they wait on screen for a moment before one is sent.
 */
export function usePaymentStep(status: DisbursementStatus = "SCHEDULED") {
  const next = AFTER_DISBURSEMENT[status];
  const [opened, setOpened] = useState<DisbursementStatus[] | undefined>(next);
  const steps = opened ?? next;
  const [chosen, choose] = useState(steps[0]);
  const refused = (error: unknown): never => {
    if (isTransitionRefused(error)) setOpened(undefined);
    throw error;
  };
  return { steps, step: chosen && steps.includes(chosen) ? chosen : steps[0], choose, refused, settled: useSettled(steps.join()) };
}
