// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRefused, type RefusedProps } from "./use-refused";

/** What a due change that could not apply leaves to do in its row of the inbox; the row's reason says why. */
export function InboxRefused(p: RefusedProps) {
  const { press, failed } = useRefused({ ...p, row: true });
  return press && <div className="row">{press}{failed}</div>;
}
