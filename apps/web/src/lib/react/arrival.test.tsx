// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { expect, test } from "vitest";
import { opening } from "../opening";
import { useReadOnOpen } from "./arrival";

test("an answer read ahead is drawn where the console opens; on a later visit, or after a change, the screen waits for a new one", async () => {
  const read = { queryKey: ["/api/v1/contracts"], queryFn: async () => "new" };
  const client = new QueryClient({ defaultOptions: { queries: { staleTime: 30_000 } } });
  client.setQueryData(read.queryKey, "read ahead");
  function Screen() {
    const { isPending, data, isFetching } = useReadOnOpen(read);
    return `${isPending ? "waiting" : data}${isFetching ? ", asked again" : ""}`;
  }
  const opened = () => renderToStaticMarkup(<QueryClientProvider client={client}><Screen /></QueryClientProvider>);
  try {
    expect(opened()).toBe("read ahead");
    opening.first = false;
    expect(opened()).toBe("waiting, asked again");
    opening.first = true;
    await client.invalidateQueries({ queryKey: read.queryKey });
    expect(opened()).toBe("waiting, asked again");
  } finally { opening.first = true; client.clear(); }
});
