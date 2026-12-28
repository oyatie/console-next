// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ComponentProps } from "react";
import { focusFirst } from "../../../lib/react/focus-once";
import { part } from "../../../lib/react/part";
import { Field, TextInput } from "../../../ui/field/field";

const Pick = part(() => import("./bank-pick").then((m) => m.BankPick));

/**
 * `BankPick` for a form that opens on a page: its search comes with the form, and until then the bank on file stands in the
 * same box. The list opens as the search comes for somebody who pressed the box meanwhile and is still there.
 */
export function BankField(p: Omit<ComponentProps<typeof Pick>, "frame" | "focus"> & { focus?: boolean }) {
  const [pressed, setPressed] = useState(false);
  return <Pick {...p} focus={pressed ? "open" : p.focus} frame={<Field label={p.label} required={p.required}>
    {(f) => <TextInput {...f} ref={p.focus ? focusFirst : undefined} readOnly value={p.value?.bank_name ?? ""} onClick={() => setPressed(true)} onBlur={() => setPressed(false)} />}
  </Field>} />;
}
