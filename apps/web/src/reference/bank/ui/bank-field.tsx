// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ComponentProps } from "react";
import { t } from "@console/i18n";
import { focusOnOpen } from "../../../lib/react/focus-once";
import { part } from "../../../lib/react/part";
import { Field } from "../../../ui/field/field";
import { PathHeld } from "../../../ui/path-picker/path-held";

const Pick = part(() => import("./bank-pick").then((m) => m.BankPick));
// oxlint-disable-next-line react/only-export-components -- The page with the button of such a form fetches the search while it is idle.
export const bankSearch = [Pick.ahead];

/**
 * `BankPick` for a form that opens on a page: its search comes with the form, and until then the bank on file stands in the
 * same box. The list opens as the search comes for somebody who pressed the box meanwhile and is still there.
 */
export function BankField(p: Omit<ComponentProps<typeof Pick>, "frame" | "focus"> & { focus?: boolean }) {
  const [pressed, setPressed] = useState(false);
  return <Pick {...p} focus={pressed ? "open" : p.focus} frame={<Field label={p.label} required={p.required}>
    {(f) => <PathHeld {...f} ref={p.focus ? focusOnOpen : undefined} text={p.value?.bank_name ?? ""} placeholder={t("identifiers.bank.find")} onClick={() => setPressed(true)} onBlur={() => setPressed(false)} />}
  </Field>} />;
}
