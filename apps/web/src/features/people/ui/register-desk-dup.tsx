// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useRef } from "react";
import { t } from "@console/i18n";
import type { DupPick } from "../domain/register";
import { RegisterDup } from "./register-dup";
import type { RegisterForm } from "./use-register-form";

/** The duplicate question beside the form. It takes the focus as it opens: nothing is registered before its answer. */
export function RegisterDeskDup({ form: f, whenQuiet }: { form: RegisterForm; whenQuiet: (focus: () => void) => () => void }) {
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => whenQuiet(() => root.current?.querySelector<HTMLElement>('[role="radio"], input[type="radio"]')?.focus()), [whenQuiet]);
  // The server records why a namesake is registered; what it is here goes in as the answer is given, and stays theirs to
  // change. Every tenant's list holds OTHER, so an answer given before the list arrives has its reason too.
  const onPick = (p: DupPick) => f.setPick(p.verdict === "other" && !p.code ? { ...p, code: "OTHER", note: p.note || t("register.dup.noteDefault") } : p);
  return (
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- The pane scrolls, and nothing in it takes the focus while it is inert.
    <div role="group" aria-label={t("register.dup.title")} tabIndex={f.reg.isPending ? 0 : undefined}>
      <div ref={root} inert={f.reg.isPending || undefined}>
        <RegisterDup pane mine={f.mine} candidates={f.cands} places={f.options} pick={f.pick} onPick={onPick} tried={f.tried} />
      </div>
    </div>
  );
}
