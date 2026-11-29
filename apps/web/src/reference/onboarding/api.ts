// SPDX-License-Identifier: LicenseRef-Proprietary
import { get } from "../../lib/query";
import type { Modules, ModuleKey } from "./modules";
export * from "./modules";

export const moduleReady = (modules: Modules | null | undefined, key: ModuleKey) => modules?.some(module => module.key === key && module.ready) ?? false;

export const modulesQuery = { ...get("/api/v1/onboarding/modules"), retry: false, staleTime: Infinity };
