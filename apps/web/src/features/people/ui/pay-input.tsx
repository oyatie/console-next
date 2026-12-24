// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps } from "react";
import { fmtNumber } from "@console/i18n/format";
import { TextInput } from "../../../ui/field/field";
import { typedWhole } from "../../../ui/number-field/number-format";

/** A pay in won. Text that is no whole amount stays, to be corrected; so does a point, without which the next digits typed would join the amount. */
export const PayInput = ({ value, onChange, ...p }: Omit<ComponentProps<typeof TextInput>, "value" | "onChange"> & { value: string; onChange: (pay: string) => void }) => (
  <TextInput
    {...p}
    className="num"
    inputMode="numeric"
    value={/^\d+$/.test(value) ? fmtNumber(Number(value)) : value}
    onChange={({ target: { value: text } }) => onChange(/[.\uff0e]/.test(text) ? text : typedWhole(text, text))}
  />
);
