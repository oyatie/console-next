// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect } from "react";
import { useQuery } from "@tanstack/react-query";
import { get } from "../lib/query";
import { settingsQuery } from "../reference/settings/api";
import {
  applyDomExperience,
  EXPERIENCE_SOURCE_KEY,
  readStoredExperience,
  resolveEffectiveExperience,
  writeStoredExperience,
} from "./dom";

export {
  EXPERIENCE_SOURCE_KEY,
  readStoredExperience,
  resolveEffectiveExperience,
  writeStoredExperience,
};

export const workspaceQuery = { ...get("/api/v1/me/workspace"), staleTime: 5 * 60_000, retry: false };

const LEGACY_ROLLBACK_KEY = "console.experience.rollback";

function clearLegacyRollback(): boolean {
  try {
    sessionStorage.removeItem(LEGACY_ROLLBACK_KEY);
    return true;
  } catch {
    return false;
  }
}

export function useExperienceSync(enabled: boolean): void {
  useEffect(() => {
    void clearLegacyRollback();
  }, []);
  const workspace = useQuery({ ...workspaceQuery, enabled });
  const settings = useQuery({ ...settingsQuery, enabled });
  useEffect(() => {
    if (!enabled) return;
    if (!workspace.isSuccess && !settings.isSuccess) return;
    const layout = workspace.data?.layout && typeof workspace.data.layout === "object" && !Array.isArray(workspace.data.layout)
      ? workspace.data.layout
      : undefined;
    const items = Array.isArray(settings.data?.items) ? settings.data.items : undefined;
    const resolved = resolveEffectiveExperience({ workspaceLayout: layout, settingsItems: items, storedDevice: readStoredExperience() });
    writeStoredExperience(resolved.id, resolved.source);
    applyDomExperience(resolved.id, resolved.source);
  }, [enabled, workspace.isSuccess, workspace.data, settings.isSuccess, settings.data]);
}
