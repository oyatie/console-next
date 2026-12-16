// SPDX-License-Identifier: LicenseRef-Proprietary
/** What a chunked send did: each answered chunk's answer and its people, the chunk that failed with its error, and who was never sent. */
export type Chunked<T, R> = { answers: R[]; sent: T[]; failed: { items: T[]; error: unknown } | null; unsent: T[] };

/**
 * Sends `items` as requests of at most `size` (the server's per-request cap), one after another, so a selection of any
 * size goes in one press. With `by`, a request never mixes items whose `by` differs (one act per request; items come
 * grouped). The first chunk that fails stops the rest: a refusal is answered, or an unknown outcome checked, before
 * anything more is sent. The same items in the same order always make the same chunks, so sending what was left again
 * starts with the very request that failed (and its idempotency key).
 */
export async function sendInChunks<T, R>(items: readonly T[], size: number, send: (chunk: T[]) => Promise<R>, by?: (item: T) => unknown): Promise<Chunked<T, R>> {
  if (!Number.isInteger(size) || size < 1) throw new RangeError(`chunk size ${size}`);
  const answers: R[] = [];
  for (let at = 0; at < items.length; ) {
    let end = Math.min(at + size, items.length);
    if (by) for (let i = at + 1; i < end; i++) if (by(items[i]!) !== by(items[at]!)) end = i;
    const chunk = items.slice(at, end);
    try {
      answers.push(await send(chunk));
    } catch (error) {
      return { answers, sent: items.slice(0, at), failed: { items: chunk, error }, unsent: items.slice(end) };
    }
    at = end;
  }
  return { answers, sent: [...items], failed: null, unsent: [] };
}
