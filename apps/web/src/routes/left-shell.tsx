// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { useFormerUntil } from "../lib/react/former";
import { FormerShell } from "./former-shell";
import { HandoverShell } from "./handover-shell";

/** The two pages of people who have left, in one part of their own: the first page of everybody else carries only its name. */
export const LeftShell = ({ children }: { children: ReactNode }) => useFormerUntil() ? <FormerShell>{children}</FormerShell> : <HandoverShell />;
