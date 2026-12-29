// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useRef } from "react";
import { announce } from "../../lib/react/announce";
import { farAbove } from "./whole-amount";

/** The question about an amount far above the one on record, spoken once when it appears and not again at each key. */
export function useFarAbove(text: string, recorded: string | number | null | undefined): string | undefined {
  const question = farAbove(text, String(recorded ?? ""));
  const asked = useRef(false);
  useEffect(() => {
    if (question && !asked.current) announce(question);
    asked.current = question !== undefined;
  }, [question]);
  return question;
}
