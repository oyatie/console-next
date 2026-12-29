// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps, ReactNode } from "react";
import { ChevronDown } from "lucide-react";
import s from "./path-picker.module.css";

/** `PathPicker`'s box while its script is on the way: the same size and look, with the path chosen. A press anywhere in it is the input's. */
export function PathHeld({ text, icon, ...input }: Omit<ComponentProps<"input">, "value" | "className"> & { text: string; icon?: ReactNode }) {
  return <div className={s.picker} data-chosen={text ? true : undefined}>
    <label className={s.box}>
      {icon != null && <span className={s.icon}>{icon}</span>}
      <input {...input} className={s.input} readOnly value={text} />
      <ChevronDown className={s.arrow} size={16} aria-hidden />
    </label>
  </div>;
}
