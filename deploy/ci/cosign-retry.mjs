// SPDX-License-Identifier: LicenseRef-Proprietary
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

export const signatureRefusal = /no (matching )?signatures?|none of the expected identities matched|certificate.*(identity|subject)/i;
// cosign's own retries of a Sigstore or registry request are brief (two tries for the transparency log). Production
// follows only a first-attempt platform run, and a production promotion attempt is not re-run without the owner, so an
// outage that outlasts them (a server error, throttling, a refused or reset connection, a timeout) is tried again for
// about two minutes. A refusal, or any other client error, is the answer and fails at once.
export const outage = /\b(status( code)?|returned) (5\d\d|429)\b|connection (refused|reset)|timeout|timed out|deadline exceeded/i;
const answer = /\b(status( code)?|returned) 4(?!29)\d\d\b/i;
const backoff = [5, 15, 30, 60];
const pause = ms => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);

export const retryOutages = (execute, sleep = pause) => (bin, args, options) => {
  for (let attempt = 1; ; attempt++) {
    try { return execute(bin, args, options); } catch (error) {
      // cosign ends with its whole error, which may span lines; the command line and progress notes before it are not read.
      const reason = String(error.message).split('error during command execution: ').at(-1).trim();
      if (bin !== 'cosign' || attempt > backoff.length || !outage.test(reason) || answer.test(reason) ||
        signatureRefusal.test(reason)) throw error;
      console.log(`cosign ${args[0]} attempt ${attempt} of ${backoff.length + 1} failed, trying again in ${backoff[attempt - 1]}s: ${reason}`);
      sleep(backoff[attempt - 1] * 1000);
    }
  }
};

// `node deploy/ci/cosign-retry.mjs cosign <arguments>` runs cosign under that rule. Its output passes through, stderr as
// it is written, and the exit code is cosign's.
if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [bin, ...args] = process.argv.slice(2);
  try {
    process.stdout.write(retryOutages((bin, args) => execFileSync(bin, args, {encoding:'utf8', maxBuffer:64 * 1024 * 1024}))(bin, args));
  } catch (error) {
    process.stdout.write(error.stdout ?? '');
    if (typeof error.status !== 'number') console.error(error.message);
    process.exitCode = error.status ?? 1;
  }
}
