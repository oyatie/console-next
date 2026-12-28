// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId, useState } from "react";
import { reportLostPhone } from "@console/api";
import { t } from "@console/i18n";
import { focusSoon } from "../lib/react/announce";
import { signInError } from "../lib/refusal";
import { Button, Form } from "../ui/button/button";
import { Field, TextInput } from "../ui/field/field";
import { rememberedDomains } from "./sign-in-id";
import { parseSignInId } from "./sign-in-id-input";

/** Whom to ask, and a report to them that a phone is gone. The answer is the same for every name and changes no login; it repeats the name, so a slip of the finger is seen. */
export function SignInHelp({ defaultId, busy }: { defaultId: string; busy: boolean }) {
  const line = useId();
  const [typed, setTyped] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [state, setState] = useState<"idle" | "sending" | "sent">("idle");
  const field = useId();
  const id = typed ?? defaultId;
  const held = busy || state === "sending";
  const send = async () => {
    const parsed = parseSignInId(id, rememberedDomains());
    if (parsed.kind !== "ok") return setProblem(parsed.kind === "invalid" ? t(parsed.nonAscii ? "auth.login.id.nonAscii" : "auth.login.id.invalid") : t("auth.login.id.needDomain"));
    setState("sending");
    try {
      await reportLostPhone(parsed.id);
      setTyped(parsed.id);
      setState("sent");
      focusSoon(line);
    } catch (e) {
      setProblem(signInError(e));
      setState("idle");
    }
  };
  return (
    <>
      <p className="muted" id={line} tabIndex={-1}>{state === "sent" ? <><strong>{id}</strong> · {t("auth.login.lost.sent")}</> : t("auth.login.help")}</p>
      {state === "sent" ? <Button onClick={() => { setState("idle"); focusSoon(field); }}>{t("auth.login.lost.again")}</Button> : (
        <details open={typed !== null || undefined}>
          <summary>{t("auth.login.lost")}</summary>
          <Form className="form" onSubmit={() => void send()}>
            <Field id={field} label={t("auth.login.id")} required={null} error={problem ?? undefined}>
              {(p) => (
                <TextInput {...p} readOnly={held} autoComplete="username" autoCapitalize="none" autoCorrect="off" spellCheck={false} inputMode="email"
                  value={id} onChange={(e) => (setTyped(e.target.value), setProblem(null))} />
              )}
            </Field>
            <Button type="submit" disabled={held}>{t("auth.login.lost.send")}</Button>
          </Form>
        </details>
      )}
    </>
  );
}
