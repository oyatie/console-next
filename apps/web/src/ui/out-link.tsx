// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";

/** A link out of the app, only for addresses this code names: the web opens beside the page, another app's own address is handed over to it. */
export function OutLink({ href, className, children }: { href: string; className?: string; children: ReactNode }) {
  return <a href={href} className={className} {...(href.startsWith("https:") && { target: "_blank", rel: "noopener noreferrer" })}>{children}</a>;
}
