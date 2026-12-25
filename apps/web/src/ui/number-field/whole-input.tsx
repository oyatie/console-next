// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps } from "react";
import { TextInput } from "../field/text-input";
import { typedWhole, wholeText } from "./whole-amount";

/**
 * A box for a whole amount inside a form that keeps its own text: grouped once it reads as one, and otherwise exactly as
 * typed or pasted. The form reads it with `wholeOf` and refuses what that cannot read, so nothing is dropped unseen.
 */
export function WholeInput({ value, onValue, ...rest }: Omit<ComponentProps<typeof TextInput>, "value" | "onChange"> & { value: string; onValue: (text: string) => void }) {
  return <TextInput {...rest} className="num" inputMode="numeric" value={wholeText(value)} onChange={(e) => onValue(typedWhole(e.target.value))} />;
}
