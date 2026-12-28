// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef, useState } from "react";
import { KeyRound } from "lucide-react";
import { t } from "@console/i18n";
import { outcomeUnknown, useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { PasskeyError } from "../../../lib/react/passkey-error";
import { LocalRefusal } from "../../../lib/refusal";
import { Composer } from "../../../ui/composer/composer";
import { createEmployeeLogins, type EmployeeLogins } from "../api";
import { freshMatching } from "../api/matching";
import { suggestLogin } from "../domain/sign-in-id";
import { IssuedCodes } from "./logins-issued";
import { useMatching } from "./use-roster";

/** The most people the server takes at once. */
const MAX = 1000;

/** The answer to new codes for `people`, in the place of what was said about them before. */
const joined = (made: EmployeeLogins, renewed: EmployeeLogins, people: ReadonlySet<string>): EmployeeLogins => ({
  issued: [...made.issued, ...renewed.issued],
  left_out: [...made.left_out.filter((p) => !people.has(p.employee_id)), ...renewed.left_out],
});

/**
 * Logins for the people picked on the roster or just imported: one press, one passkey, and a code for everybody who never
 * signed in and holds none. The server leaves the others out; whose slip is lost is renewed from the answer.
 */
export function LoginsSheet({ people, onClose }: {
  /** Names by employee id; a name suggests the sign-in ID. */
  people: ReadonlyMap<string, string>;
  onClose: () => void;
}) {
  const [made, setMade] = useState<EmployeeLogins | null>(null);
  const count = people.size;
  const unanswered = useRef(false);
  const run = useCommand({
    // `renew`: the people whose open code ends with a new one; everybody asked for when left out.
    run: async (renew: readonly string[] | undefined, key: string) => {
      const employees = (renew ?? [...people.keys()]).map((id) => ({ employee_id: id, sign_in_id: suggestLogin(people.get(id) ?? "") || undefined }));
      try {
        return await createEmployeeLogins(employees, key, renew ? "ALL" : unanswered.current ? "UNANSWERED" : undefined);
      } catch (error) {
        // Codes nobody saw are worth nothing and a new press ends them: nothing to check, unlike other lost answers.
        if (!outcomeUnknown(error)) throw error;
        unanswered.current = true;
        throw new LocalRefusal(t("accounts.logins.unanswered"));
      }
    },
    invalidates: ["/api/v1/directory", "/api/v1/users"],
    onSuccess: (out, renew) => setMade((before) => (before && renew ? joined(before, out, new Set(renew)) : out)),
    forget: true,
  });
  const refusal = run.error instanceof LocalRefusal ? <CommandError error={run.error} /> : <PasskeyError error={run.error} />;
  if (made) return <IssuedCodes made={made} refusal={refusal} renewing={run.isPending} onRenew={run.mutate} onDone={onClose} />;
  return (
    <Composer
      commitId="people-logins"
      kicker={<><KeyRound size={14} aria-hidden />{t("people.tab.accounts")}</>}
      title={t("accounts.logins.title", { count })}
      onClose={onClose}
      pending={run.isPending}
      notice={refusal}
      consequence={t("accounts.logins.consequence")}
      action={{ kind: "firstCode", mode: "issueCode", count }}
      blocked={count > MAX ? { reason: t("accounts.logins.tooMany", { max: MAX }) } : undefined}
      onSubmit={() => run.mutate(undefined)}
    >
      {null}
    </Composer>
  );
}

/** The same for everybody the roster lists, opened by its address (Home and the import's result link to it). */
export function LoginsOfList({ query, total, onClose }: { query: object; total: number | undefined; onClose: () => void }) {
  const [open] = useState(Date.now);
  const listed = useMatching(query, total, true, open);
  // Held once read: a later re-read of the list must not take the codes off the screen.
  const [people, setPeople] = useState<ReadonlyMap<string, string>>();
  const fresh = freshMatching(listed);
  if (!people && fresh?.items.length) setPeople(new Map(fresh.items.map((e) => [e.id, e.name])));
  return people ? <LoginsSheet people={people} onClose={onClose} /> : null;
}
