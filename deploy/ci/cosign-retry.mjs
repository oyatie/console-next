// SPDX-License-Identifier: LicenseRef-Proprietary
import { execFileSync } from 'node:child_process';

const signatureRefusal = /no (matching )?signatures?|none of the expected identities matched|certificate.*(identity|subject)/i;
// cosign's own retries of a Sigstore or registry request are brief (two tries for the transparency log). Production
// follows only a first-attempt platform run, and a production promotion attempt is not re-run without the owner, so an
// outage that outlasts them (a server error, throttling, a refused or reset connection, a timeout) is tried again for
// about two minutes. A refusal, or any other client error, is the answer and fails at once. The other registry tools
// word a failed request in their own ways, and GitHub's registry names throttling by its error code alone.
export const outage = /\b(status( code)?|returned) (5\d\d|429)\b|unexpected (http )?status\b.*: (5\d\d|429)\b|\bHTTP (5\d\d|429)\b|toomanyrequests|429 too many requests|connection (refused|reset)|timeout|timed out|deadline exceeded/i;
const answer = /\b(status( code)?|returned) 4(?!29)\d\d\b/i;
export const backoff = [5, 15, 30, 60];
// cosign ends with its whole error, which may span lines; the command line and progress notes before it are not read.
const reasonOf = error => String(error.message).replace(/^Command failed: .*(\n|$)/, '').split('error during command execution: ').at(-1).trim();
// For assert.throws where a verification has to fail: true for the one refusal it expects, else cosign's error. An outage
// can stand in the text of a refusal.
const refused = expected => error => {
  const reason = reasonOf(error);
  if (expected.test(reason) && !outage.test(reason)) return true;
  throw error;
};
export const refusedUnsigned = refused(/^no signatures found$/);
export const refusedSigner = refused(/no matching CertificateIdentity found|none of the expected identities matched/);
// cosign drops the error of a lookup and reports on what it did find: nothing, or only one of the two records.
const notFound = /^(no signatures found|no matching attestations:|no valid bundles exist in registry|none of the attestations matched the predicate type: .*)$/;
// buildx looks up only an image that was pushed before, and GitHub's registry can miss it for a moment. For the other
// tools an absent artifact is an answer.
const unseen = /^ERROR: \S+: not found$/m;
const pause = ms => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);

// Only a call that leaves the same state when it runs twice may name its tool here. Where there has to
// be a signature, one that was not found is looked for again too.
export const retryOutages = (execute, sleep = pause, tools = ['cosign'], signed = true) => (bin, args, options) => {
  for (let attempt = 1; ; attempt++) {
    try { return execute(bin, args, options); } catch (error) {
      const reason = reasonOf(error);
      const lost = signed && notFound.test(reason) || bin === 'buildx' && unseen.test(reason) ||
        outage.test(reason) && !answer.test(reason) && !signatureRefusal.test(reason);
      if (!tools.includes(bin) || attempt > backoff.length || !lost) throw error;
      // On stderr, because a caller may save the tool's output.
      console.error(`${bin} ${args[0]} attempt ${attempt} of ${backoff.length + 1} failed, trying again in ${backoff[attempt - 1]}s: ${reason}`);
      sleep(backoff[attempt - 1] * 1000);
    }
  }
};

// `node deploy/ci/cosign-retry.mjs <tool> <arguments>` runs that registry tool under the rule. The answering try's output
// passes through, stderr from every try, and the exit code is the tool's.
if (import.meta.main) {
  const [bin, ...args] = process.argv.slice(2);
  try {
    process.stdout.write(retryOutages((bin, args) => execFileSync(bin, args, {encoding:'utf8', maxBuffer:64 * 1024 * 1024}), pause, [bin])(bin, args));
  } catch (error) {
    process.stdout.write(error.stdout ?? '');
    if (typeof error.status !== 'number') console.error(error.message);
    process.exitCode = error.status ?? 1;
  }
}
