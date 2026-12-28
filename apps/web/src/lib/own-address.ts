// SPDX-License-Identifier: LicenseRef-Proprietary
const HERE = "https://own.invalid";

/** `raw` as an address inside this app (path, search, fragment), read the way a browser reads it; null when it leads anywhere else. */
export function ownAddress(raw: string): string | null {
  if (!raw.startsWith("/") || !URL.canParse(raw, HERE)) return null;
  const url = new URL(raw, HERE);
  const own = url.pathname + url.search + url.hash;
  // "/.//host" resolves to the path "//host", which is another site once it is opened.
  return url.origin === HERE && !own.startsWith("//") ? own : null;
}
