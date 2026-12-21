// SPDX-License-Identifier: LicenseRef-Proprietary
import { useMemo, useState } from "react";

type PagedRead = { hasNextPage: boolean; isFetchingNextPage: boolean; fetchNextPage: () => unknown };

/**
 * A paged list's rows while `hold` is on (people are picked): the rows shown when the hold began, and every page the
 * reader asks for by reaching the end. A page that lands unasked (read ahead in an idle moment, or already on its way
 * at the press) waits: joining unpicked, it would change what the selection offers. Reaching the end shows the rows
 * already held back before it reads anything, and asks for one page at a time, so a held list never reads in a loop.
 */
export function useHeldList<T>(read: PagedRead, rows: T[], hold: boolean) {
  // Track the count before the pick. The first render with a selection can already include a page
  // the header didn't cover. A restored selection still needs its first page when the list opens empty.
  const [shown, setShown] = useState(rows.length);
  const [asked, setAsked] = useState(false);
  if (!hold || shown === 0) {
    if (shown !== rows.length) setShown(rows.length);
    if (asked) setAsked(false);
  } else if (asked && !read.isFetchingNextPage && rows.length > shown) {
    setShown(rows.length);
    setAsked(false);
  }
  const count = hold ? Math.min(shown, rows.length) : rows.length;
  const held = useMemo(() => (count === rows.length ? rows : rows.slice(0, count)), [rows, count]);
  const unshown = rows.length - count;
  return {
    rows: held,
    hasMore: unshown > 0 || read.hasNextPage,
    loadMore: () => {
      if (unshown > 0) return setShown(rows.length);
      if (!read.hasNextPage || read.isFetchingNextPage) return;
      if (hold) setAsked(true);
      void read.fetchNextPage();
    },
  };
}
