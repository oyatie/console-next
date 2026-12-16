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
  const [shown, setShown] = useState<number | null>(null);
  const [asked, setAsked] = useState(false);
  if (hold && shown === null) setShown(rows.length);
  if (!hold && shown !== null) {
    setShown(null);
    setAsked(false);
  }
  // The page the reader asked for has landed: it joins the list.
  if (hold && asked && !read.isFetchingNextPage && shown !== null && rows.length > shown) {
    setShown(rows.length);
    setAsked(false);
  }
  const count = hold && shown !== null ? Math.min(shown, rows.length) : rows.length;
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
