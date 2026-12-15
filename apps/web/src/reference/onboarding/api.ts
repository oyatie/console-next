// SPDX-License-Identifier: LicenseRef-Proprietary
import { get } from "../../lib/query";

// The shell's menu is drawn from it (meta.rail): a command that re-reads it lands its answer with the command's result.
export const modulesQuery = { ...get("/api/v1/onboarding/modules"), retry: false, staleTime: Infinity, meta: { rail: true } };
