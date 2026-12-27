// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import type { ComponentProps } from "react";
import { mySub } from "../api";
import { BlockLogin } from "./account-block";
import { IssuedCode } from "./account-issued-code";
import { IssueCode, ResetSignIn } from "./account-reset";
import type { Issued } from "./use-issue-code";

type User = ComponentProps<typeof IssueCode>["u"] & ComponentProps<typeof BlockLogin>["u"] & { has_passkey: boolean };

/** What an administrator does to somebody else's login: a new phone's code, and the block with its undo. */
export function LoginActs({ u, left, onRecorded }: { u: User; left: boolean; onRecorded: () => void }) {
  const [issued, setIssued] = useState<Issued | null>(null);
  if (u.id === mySub()) return null;
  return (
    <>
      {u.is_active && !u.has_passkey && <IssueCode u={u} onIssued={setIssued} />}
      {/* No undo after an exit: a login for somebody who left follows the rehire. */}
      {(u.is_active || !left) && <div className="row">
        {u.is_active && u.has_passkey && <ResetSignIn u={u} onIssued={setIssued} />}
        <BlockLogin u={u} onRecorded={onRecorded} />
      </div>}
      <IssuedCode issued={issued} onDone={() => (setIssued(null), onRecorded())} />
    </>
  );
}
