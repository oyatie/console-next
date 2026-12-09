// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";

/** Renders the Console screen; the deprecated `baseline` prop is retained temporarily while call sites are cleaned up. */
export function ExperienceSwitch({ children }: { baseline?: () => ReactNode; children: () => ReactNode }) {
  return <>{children()}</>;
}
