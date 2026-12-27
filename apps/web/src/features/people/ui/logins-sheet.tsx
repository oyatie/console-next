// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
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

/**
 * Logins for the people picked on the roster or just imported: one press, one passkey, and a code for everybody who never
 * signed in. The server leaves out whoever needs none, so the same press on everybody also renews the codes of those who
 * have not signed in yet.
 */
export function LoginsSheet({ people, onClose }: {
  /** Names by employee id; a name suggests the sign-in ID. */
  people: ReadonlyMap<string, string>;
  onClose: () => void;
}) {
  const [made, setMade] = useState<EmployeeLogins | null>(null);
  const count = people.size;
  const run = useCommand({
    run: async (_: void, key: string) => {
      const employees = [...people].map(([id, name]) => ({ employee_id: id, sign_in_id: suggestLogin(name) || undefined }));
      try {
        return await createEmployeeLogins(employees, key);
      } catch (error) {
        // Codes nobody saw are worth nothing and a new press ends them: nothing to check, unlike other lost answers.
        throw outcomeUnknown(error) ? new LocalRefusal(t("accounts.logins.unanswered")) : error;
      }
    },
    invalidates: ["/api/v1/directory", "/api/v1/users"],
    onSuccess: setMade,
    forget: true,
  });
  if (made) return <IssuedCodes made={made} onDone={onClose} />;
  return (
    <Composer
      commitId="people-logins"
      kicker={<><KeyRound size={14} aria-hidden />{t("people.tab.accounts")}</>}
      title={t("accounts.logins.title", { count })}
      onClose={onClose}
      pending={run.isPending}
      notice={run.error instanceof LocalRefusal ? <CommandError error={run.error} /> : <PasskeyError error={run.error} />}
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
