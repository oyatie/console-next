// SPDX-License-Identifier: LicenseRef-Proprietary
import { i18n } from "@console/i18n";
import { hasUnsavedInput, installDirtyTracker } from "./dirty-guard";
import { experiences } from "./table";

export { hasUnsavedInput, installDirtyTracker };
type ExperienceId = (typeof experiences)[number]["id"];
type ExperienceSource = "personal" | "tenant";

export const EXPERIENCE_SOURCE_KEY = "console.experience.source";
type ExperienceChoice = ExperienceId | "tenant";

type MinimalStorage = Pick<Storage, "getItem" | "setItem" | "removeItem">;

const EXPERIENCE_EVENT = "console:experience";
const EXPERIENCE_KEY = "console.experience";

// Console is the sole shipped experience; any retired id ("baseline", "control-room", "warm-clear") resolves to Console.
function normalizeExperienceId(value: unknown): unknown {
  return value === "control-room" || value === "baseline" || value === "warm-clear" ? "console" : value;
}

function isKnownExperienceId(value: unknown): value is ExperienceId {
  return typeof value === "string" && experiences.some(experience => experience.id === value);
}

function defaultStorage(): MinimalStorage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

export function readStoredExperience(storage: MinimalStorage | null = defaultStorage()): {
  id: ExperienceId | null;
  source: ExperienceSource | null;
} {
  if (!storage) return { id: null, source: null };
  try {
    const rawId = normalizeExperienceId(storage.getItem(EXPERIENCE_KEY));
    const rawSource = storage.getItem(EXPERIENCE_SOURCE_KEY);
    return {
      id: isKnownExperienceId(rawId) ? rawId : null,
      source: rawSource === "personal" || rawSource === "tenant" ? rawSource : null,
    };
  } catch {
    return { id: null, source: null };
  }
}

export function writeStoredExperience(
  id: ExperienceId,
  source: ExperienceSource,
  storage: MinimalStorage | null = defaultStorage(),
): boolean {
  if (!storage) return false;
  try {
    if (source === "tenant" && id === "console") {
      storage.removeItem(EXPERIENCE_KEY);
      storage.removeItem(EXPERIENCE_SOURCE_KEY);
    } else {
      storage.setItem(EXPERIENCE_KEY, id);
      storage.setItem(EXPERIENCE_SOURCE_KEY, source);
    }
    return true;
  } catch {
    return false;
  }
}

export function resolveEffectiveExperience({
  workspaceLayout,
  settingsItems,
  storedDevice,
}: {
  workspaceLayout: Record<string, unknown> | undefined;
  settingsItems: readonly { key: string; value: unknown }[] | undefined;
  storedDevice: { id: ExperienceId | null; source: ExperienceSource | null };
}): {
  id: ExperienceId;
  choice: ExperienceChoice;
  tenantId: ExperienceId;
  source: ExperienceSource;
} {
  const settingRow = settingsItems?.find(item => item.key === "display.experience");
  const normalizedSetting = settingRow ? normalizeExperienceId(settingRow.value) : undefined;
  const tenantId: ExperienceId = isKnownExperienceId(normalizedSetting) ? normalizedSetting : "console";
  const rawChoice = workspaceLayout && Object.hasOwn(workspaceLayout, "experience")
    ? normalizeExperienceId(workspaceLayout.experience)
    : undefined;

  if (isKnownExperienceId(rawChoice)) {
    return { id: rawChoice, choice: rawChoice, tenantId, source: "personal" };
  }
  if (rawChoice === "tenant") {
    return { id: tenantId, choice: "tenant", tenantId, source: "tenant" };
  }
  if (storedDevice.id !== null && storedDevice.source !== "tenant") {
    return { id: storedDevice.id, choice: storedDevice.id, tenantId, source: "personal" };
  }
  const id: ExperienceId = settingsItems !== undefined ? tenantId : (storedDevice.id ?? "console");
  return { id, choice: "tenant", tenantId, source: "tenant" };
}

// Console draws business dates as ISO days by default.
i18n.dateStyle = () => "iso";
if (typeof document !== "undefined") installDirtyTracker(document);

export function applyDomExperience(id: ExperienceId, source: ExperienceSource): void {
  void source;
  if (typeof document === "undefined") return;
  installDirtyTracker(document);
  const root = document.documentElement;
  const previous = root.dataset.experience;
  if (previous !== id) {
    root.dataset.experience = id;
  }
  if (root.dataset.experience !== previous && typeof window !== "undefined") {
    window.dispatchEvent(new Event(EXPERIENCE_EVENT));
  }
}
