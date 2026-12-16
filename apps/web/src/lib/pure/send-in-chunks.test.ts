// SPDX-License-Identifier: LicenseRef-Proprietary
import { describe, expect, it } from "vitest";
import { ApiError } from "@console/api";
import { sendInChunks } from "./send-in-chunks";

const people = (n: number) => Array.from({ length: n }, (_, i) => `p${i + 1}`);

describe("sendInChunks", () => {
  it("splits 1,029 people into requests of at most the cap, in the order picked", async () => {
    const sent: string[][] = [];
    const run = await sendInChunks(people(1029), 500, async (chunk) => (sent.push(chunk), chunk.length));
    expect(sent.map((c) => c.length)).toEqual([500, 500, 29]);
    expect(sent.flat()).toEqual(people(1029));
    expect(run).toEqual({ answers: [500, 500, 29], sent: people(1029), failed: null, unsent: [] });
  });

  it("sends one request for a selection at or under the cap, and none for nobody", async () => {
    const sizes: number[] = [];
    await sendInChunks(people(500), 500, async (chunk) => sizes.push(chunk.length));
    expect(sizes).toEqual([500]);
    const none = await sendInChunks([], 500, async () => sizes.push(-1));
    expect(sizes).toEqual([500]);
    expect(none).toEqual({ answers: [], sent: [], failed: null, unsent: [] });
  });

  it("sends the next chunk only after the server answered the one before", async () => {
    const log: string[] = [];
    let release: () => void = () => {};
    const first = new Promise<void>((r) => (release = r));
    const run = sendInChunks(people(3), 1, async (chunk) => {
      log.push(`start ${chunk[0]}`);
      if (chunk[0] === "p1") await first;
      log.push(`end ${chunk[0]}`);
    });
    await Promise.resolve();
    expect(log).toEqual(["start p1"]);
    release();
    await run;
    expect(log).toEqual(["start p1", "end p1", "start p2", "end p2", "start p3", "end p3"]);
  });

  it("stops at a server 5xx: what was applied, the chunk whose outcome is unknown, and who was never sent", async () => {
    const failure = new ApiError(503, "unavailable", "");
    let calls = 0;
    const run = await sendInChunks(people(1029), 500, async (chunk) => {
      calls++;
      if (calls === 2) throw failure;
      return chunk.length;
    });
    expect(calls).toBe(2);
    expect(run.answers).toEqual([500]);
    expect(run.sent).toEqual(people(500));
    expect(run.failed).toEqual({ items: people(1029).slice(500, 1000), error: failure });
    expect(run.unsent).toEqual(people(1029).slice(1000));
  });

  it("stops at a lost answer (no response at all) the same way, so the chunk is checked before anything more goes", async () => {
    const lost = new TypeError("Failed to fetch");
    let calls = 0;
    const run = await sendInChunks(people(1200), 500, async () => {
      if (++calls === 1) throw lost;
    });
    expect(calls).toBe(1);
    expect(run).toEqual({ answers: [], sent: [], failed: { items: people(500), error: lost }, unsent: people(1200).slice(500) });
  });

  it("never puts two acts in one request: a chunk ends where the act changes", async () => {
    const acts = [..."aaabbbbbc"].map((act, i) => ({ act, i }));
    const sent: string[] = [];
    await sendInChunks(acts, 2, async (chunk) => void sent.push(chunk.map((x) => x.act + x.i).join(" ")), (x) => x.act);
    expect(sent).toEqual(["a0 a1", "a2", "b3 b4", "b5 b6", "b7", "c8"]);
  });

  it("refuses a cap that would send nothing or loop forever", async () => {
    await expect(sendInChunks(people(2), 0, async () => 0)).rejects.toThrow(RangeError);
    await expect(sendInChunks(people(2), 1.5, async () => 0)).rejects.toThrow(RangeError);
  });
});
