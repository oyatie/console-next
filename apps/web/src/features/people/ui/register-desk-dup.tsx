// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useRef } from "react";
import { RegisterDup } from "./register-dup";
import type { RegisterForm } from "./use-register-form";

/** The duplicate question beside the form. It takes the focus as it opens: nothing is registered before its answer. */
export function RegisterDeskDup({ form: f, whenQuiet }: { form: RegisterForm; whenQuiet: (focus: () => void) => () => void }) {
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => whenQuiet(() => root.current?.querySelector<HTMLElement>('[role="radio"], input[type="radio"]')?.focus()), [whenQuiet]);
  return (
    <div ref={root} inert={f.reg.isPending || undefined}>
      <RegisterDup pane mine={f.mine} candidates={f.cands} places={f.options} pick={f.pick} onPick={f.setPick} tried={f.tried} />
    </div>
  );
}
