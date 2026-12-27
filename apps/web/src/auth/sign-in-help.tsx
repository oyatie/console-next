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

/** Whom to ask, and a report to them that a phone is gone. The answer is the same for every name and changes no login. */
export function SignInHelp({ defaultId }: { defaultId: string }) {
  const line = useId();
  const [typed, setTyped] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [state, setState] = useState<"idle" | "sending" | "sent">("idle");
  const id = typed ?? defaultId;
  const send = async () => {
    const parsed = parseSignInId(id, rememberedDomains());
    if (parsed.kind !== "ok") return setProblem(parsed.kind === "invalid" ? t(parsed.nonAscii ? "auth.login.id.nonAscii" : "auth.login.id.invalid") : t("auth.login.id.needDomain"));
    setState("sending");
    try {
      await reportLostPhone(parsed.id);
      setState("sent");
      focusSoon(line);
    } catch (e) {
      setProblem(signInError(e));
      setState("idle");
    }
  };
  return (
    <>
      <p className="muted" id={line} tabIndex={-1}>{t(state === "sent" ? "auth.login.lost.sent" : "auth.login.help")}</p>
      {state !== "sent" && (
        <details>
          <summary>{t("auth.login.lost")}</summary>
          <Form className="form" onSubmit={() => void send()}>
            <Field label={t("auth.login.id")} required={null} error={problem ?? undefined}>
              {(p) => (
                <TextInput {...p} readOnly={state === "sending"} autoComplete="username" autoCapitalize="none" autoCorrect="off" spellCheck={false} inputMode="email"
                  value={id} onChange={(e) => (setTyped(e.target.value), setProblem(null))} />
              )}
            </Field>
            <Button type="submit" disabled={state === "sending"}>{t("auth.login.lost.send")}</Button>
          </Form>
        </details>
      )}
    </>
  );
}
