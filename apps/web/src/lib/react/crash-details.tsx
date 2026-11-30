// SPDX-License-Identifier: LicenseRef-Proprietary
import { ApiError } from "@console/api";
import type { SupportReceipt } from "../support-reference";
import { lazy, Suspense, useEffect, useState, type ComponentType } from "react";
import { loadBootCatalog } from "@console/i18n";
import { useActiveExperienceId } from "../../experience/dom";
import { SupportReference } from "./support-reference";
import { localChunk } from "../chunk-guard";
import { requestSupportReference, supportReferenceFromError } from "../support-reference";
const CrashConsoleExtras = lazy<ComponentType>(() =>
  Promise.all([localChunk(import("./crash-console-extras")), loadBootCatalog()]).then(
    ([m]) => ({ default: m.CrashConsoleExtras }),
    () => ({ default: () => null }),
  ),
);

export function CrashDetails({ error }: { error: unknown }) {
  const experience = useActiveExperienceId();
  const issued = supportReferenceFromError(error);
  const [reference, setReference] = useState<SupportReceipt>();
  useEffect(() => {
    if (supportReferenceFromError(error)) return;
    let current = true;
    void requestSupportReference().then((ref) => { if (current) setReference(ref); }, () => undefined);
    return () => { current = false; };
  }, [error]);
  const support = <SupportReference reference={issued ?? reference?.support_ref} at={error instanceof ApiError ? error.supportRefAt : reference?.support_ref_at} />;
  if (experience === "baseline") return support;
  // One boundary, the reference last: a reference that lands late adds the last line, and one that lands first waits
  // for the status link, so neither pushes the other under a pointer.
  return <Suspense fallback={null}><CrashConsoleExtras />{support}</Suspense>;
}
