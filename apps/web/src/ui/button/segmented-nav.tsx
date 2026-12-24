// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import s from "./segmented.module.css";

/** `Segmented` for two to four pages side by side: button-looking links, the current page's filled (`aria-current`). */
export const SegmentedNav = ({ label, children }: { label: string; children: ReactNode }) => <nav className={s.seg} aria-label={label}>{children}</nav>;
