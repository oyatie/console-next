// SPDX-License-Identifier: LicenseRef-Proprietary
import { Muted } from "../../../ui/muted/muted";
import { useRefused, type RefusedProps } from "./use-refused";

/** A due change that could not apply, in its row of the inbox. */
export function InboxRefused(p: RefusedProps) {
  const { title, why, press, failed } = useRefused({ ...p, row: true });
  return <div className="form" data-refused><strong>{title}</strong><Muted>{why.join(" · ")}</Muted>{press && <div className="row">{press}</div>}{failed}</div>;
}
