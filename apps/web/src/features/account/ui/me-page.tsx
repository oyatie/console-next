import { type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { readGroup } from "../../../lib/react/query-view";
import { claims, meQuery, operatorMeQuery, passkeysQuery, type Me } from "../api";
import { MeConsole } from "./me-console";

/**
 * My account, for both tiers: who I am, my passkeys, what I agreed to, and (tenant accounts) what I may do. The shell controls are
 * handed in by the route's composition file.
 */
export function MePage({ locale, singleKeys }: { locale: ReactNode; singleKeys: ReactNode }) {
  const vendor = Boolean(claims()?.platform);
  // Wait for the passkey warning's facts so it never pushes the cards below it down after they are drawn.
  const keys = useQuery(passkeysQuery);
  const me = useQuery<Me>(vendor ? operatorMeQuery : meQuery);
  const reads = readGroup([keys, me]);
  return (
    <MeConsole
      reads={reads}
      keys={keys}
      me={me}
      locale={locale}
      singleKeys={singleKeys}
    />
  );
}
