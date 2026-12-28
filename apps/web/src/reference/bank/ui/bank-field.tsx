// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps } from "react";
import { focusFirst } from "../../../lib/react/focus-once";
import { part } from "../../../lib/react/part";
import { Field, TextInput } from "../../../ui/field/field";

const Pick = part(() => import("./bank-pick").then((m) => m.BankPick));

/** `BankPick` for a form that opens on a page: its search comes with the form, and until then the bank on file stands in the same box. */
export const BankField = (p: Omit<ComponentProps<typeof Pick>, "frame">) =>
  <Pick {...p} frame={<Field label={p.label} required={p.required}>{(f) => <TextInput {...f} ref={p.focus ? focusFirst : undefined} readOnly value={p.value?.bank_name ?? ""} />}</Field>} />;
