// SPDX-License-Identifier: LicenseRef-Proprietary
import { Banner } from "../../../ui/banner/banner";
import { useRefused, type RefusedProps } from "./use-refused";

/** A due change that could not apply, on its own page. */
export function ChangeRefused(p: RefusedProps) {
  const { title, why, press, failed } = useRefused(p);
  return <><Banner tone="danger" title={title} actions={press}>{why.join("\n")}</Banner>{failed}</>;
}
