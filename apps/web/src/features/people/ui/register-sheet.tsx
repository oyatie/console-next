// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useEffect, useState } from "react";
import { Users } from "lucide-react";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { chunk } from "../../../lib/chunk-guard";
import { useKeys } from "../../../lib/react/use-keys";
import { entityName } from "../../../reference/entity/domain/names";
import { Composer } from "../../../ui/composer/composer";
import { useTrailPreview } from "./lifecycle-trail-preview";
import { RegisterError } from "./register-error";
import { RegisterFoot } from "./register-foot";
import { RegisterPerson } from "./register-person";
import { RegisterPlace } from "./register-place";
import { RegisterTerms } from "./register-terms";
import { focusFirstInput } from "./use-register-focus";
import type { RegisterForm } from "./use-register-form";
import { useReceipts } from "./use-register-receipts";
import s from "./register.module.css";

// The roster behind the sheet has it already.
const RegisterToast = lazy(() => chunk(import("./register-toast")).then((m) => ({ default: m.RegisterToast })));
const RegisterDup = lazy(() => chunk(import("./register-dup")).then((m) => ({ default: m.RegisterDup })));
const RegisterConsoleFooter = lazy(() => chunk(import("./register-console-footer")).then((m) => ({ default: m.RegisterConsoleFooter })));

function RegisterSheetInner({ form: f }: { form: RegisterForm }) {
  const { d, set, shown, reg, cands, hireRefusal, body } = f;
  // oxlint-disable-next-line react/exhaustive-effect-dependencies -- Going on to the next person is what sends the focus back to the name.
  useEffect(() => focusFirstInput(body), [body, f.turn]);
  useKeys({ "register.save": f.submit }, { region: () => body.current?.closest('[role="dialog"]') });
  const preview = useTrailPreview(["ONBOARD"], { effective_date: d.hire || undefined });
  const hasReceipts = useReceipts().length > 0;
  // One that is there on opening comes with the sheet; a later one never takes the sheet away while it loads.
  const [opened] = useState(hasReceipts);
  const receipt = <RegisterToast inline />;
  const scope = f.entities.length === 1 ? entityName(f.entities[0]) : t("register.scopeAll");

  return (
    <Composer
      open
      size="lg"
      kicker={<><Users size={12} aria-hidden />{t("register.kicker", { scope })}</>}
      title={t("register.title")}
      onClose={f.onClose}
      pending={reg.isSending}
      locked={reg.isChecking}
      notice={reg.error && !f.openingRefused && (cands.length === 0 || reg.isChecking) ? <RegisterError form={f} /> : cands.length === 0 && hasReceipts ? opened ? receipt : <Suspense fallback={null}>{receipt}</Suspense> : undefined}
      consequence={<div className={s.consequence}>{hireRefusal ?? <RegisterFoot d={d} gaps={f.gaps} tried={f.tried} dup={cands.length > 0} place={f.placeText} status={f.status} setup={f.setup} />}</div>}
      sections={preview}
      action={{ kind: "ONBOARD", mode: "apply", count: 1, continuation: "next" }}
      onSubmit={f.submit}
      incomplete={f.incomplete}
      recovery={(
        <RegisterConsoleFooter
          createMore={f.createMore}
          onCreateMore={f.setCreateMore}
          disabled={reg.isSending || reg.isChecking}
          incomplete={f.incomplete}
          onSubmit={f.submit}
        />
      )}
    >
      <div ref={body} className={s.form}>
        <RegisterPerson consoleMode d={d} set={set} shown={shown} idNumber={f.numberShown} onIdNumber={f.setNumber} />
        <Suspense fallback={null}>
          {cands.length > 0 && <RegisterDup mine={f.mine} candidates={cands} places={f.options} pick={f.pick} onPick={f.setPick} tried={f.tried} />}
        </Suspense>
        <RegisterPlace consoleMode unplaced={f.tenantWide} d={d} set={set} units={f.units} options={f.options} workplaces={f.workplaces} shown={shown} hireLabel={d.hire ? fmtDate(d.hire) : null} hidePreview={Boolean(hireRefusal)} />
        <RegisterTerms consoleMode d={d} set={set} shown={shown} today={f.today} tried={f.tried} hireRefusal={hireRefusal} />
      </div>
    </Composer>
  );
}

/**
 * registration (spec E3) below the desktop width: a wide sheet over the roster. Nothing is preselected; the foot always
 * says what is missing or what registering does, and the primary is never dead (it moves to the first gap).
 */
export function RegisterSheet({ form }: { form: RegisterForm }) {
  // The foot's actions load on opening; the sheet is drawn once they are in, so its foot never grows under the form.
  return (
    <Suspense fallback={null}>
      <RegisterSheetInner form={form} />
    </Suspense>
  );
}
