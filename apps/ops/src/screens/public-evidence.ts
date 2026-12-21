// SPDX-License-Identifier: LicenseRef-Proprietary
import { useCallback, useSyncExternalStore } from "react";
import type { OpsServiceHealth } from "../lib/api";

type PublicStatus = OpsServiceHealth["public_status"];

function verifiedTime(obs: PublicStatus["observed_at"]) {
  return obs.state === "Verified" && obs.value ? Date.parse(obs.value) : NaN;
}

// The publisher, the collector and the API run on separate machines. Synchronized clocks agree to well
// under a second; a time further ahead than this is a clock fault, not a fresh publication.
export const CLOCK_SKEW_MS = 30_000;

// A collector can successfully parse active.json even when the publisher has
// stopped producing measurements. Use its explicit expiry, never the HTTP result.
export function publicEvidence(health: OpsServiceHealth) {
  const pub = health.public_status;
  const evaluated = Date.parse(health.evaluated_at);
  const read = verifiedTime(pub.observed_at);
  const published = verifiedTime(pub.published_at);
  const expires = verifiedTime(pub.expires_at);
  const samples = Object.values(pub.components);
  if (pub.feed_ok.state !== "Verified" || pub.feed_ok.value !== true ||
      !(read <= evaluated + CLOCK_SKEW_MS && published <= evaluated + CLOCK_SKEW_MS && published < expires) ||
      !samples.length) return { reason: "unavailable" } as const;
  const incomplete = pub.unknown_components.state !== "Verified" || pub.unknown_components.value !== 0 ||
    samples.some((s) => s.state !== "Verified" || !s.value || s.value === "Unknown");
  return { remainingMs: expires - evaluated, reason: incomplete ? "incomplete" : null } as const;
}

// Measure cache residence against the server's remaining lifetime. Never compare
// the workstation clock directly with the publisher's clock or poll the API.
export function usePublicEvidence(health: OpsServiceHealth | undefined, receivedAt: number) {
  const evidence = health && publicEvidence(health);
  const remaining = evidence?.remainingMs;
  const deadline = remaining == null ? Infinity : receivedAt + remaining;
  const subscribe = useCallback((notify: () => void) => {
    if (!Number.isFinite(deadline)) return () => {};
    let timer: number;
    const check = () => {
      const delay = deadline - Date.now();
      if (delay <= 0) notify();
      else timer = window.setTimeout(check, Math.min(delay, 2_147_483_647));
    };
    check();
    document.addEventListener("visibilitychange", notify);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", notify);
    };
  }, [deadline]);
  const expired = useSyncExternalStore(subscribe, () => Date.now() >= deadline, () => remaining != null && remaining <= 0);
  return expired ? "expired" : evidence?.reason;
}
