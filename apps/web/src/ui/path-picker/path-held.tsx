// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps } from "react";
import { ChevronDown } from "lucide-react";
import s from "./path-picker.module.css";

/** `PathPicker`'s box while its script is on the way: the same size and look, with the path chosen. A press anywhere in it is the input's. */
export function PathHeld({ text, ...input }: Omit<ComponentProps<"input">, "value" | "className"> & { text: string }) {
  return <div className={s.picker} data-chosen={text ? true : undefined}>
    <label className={s.box}>
      <input {...input} className={s.input} readOnly value={text} />
      <ChevronDown className={s.arrow} size={16} aria-hidden />
    </label>
  </div>;
}
