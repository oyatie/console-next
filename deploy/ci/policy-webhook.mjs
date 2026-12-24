// SPDX-License-Identifier: LicenseRef-Proprietary
import { setTimeout } from 'node:timers/promises';

// Two replies to a write are never a verdict on its image: the API server's error when the policy webhook gave no answer
// (no endpoint, TLS, or past its call deadline), and a denial that reports the registry throttling the webhook.
export const noVerdict = /failed calling webhook "policy\.sigstore\.dev"|TOOMANYREQUESTS/;
// Only for an image known to be signed: the webhook drops the error of a bundle it could not download, so its denial can
// then say only that none exists. For an unsigned or wrongly signed image the same text is the refusal itself.
export const noSignedVerdict = new RegExp(`${noVerdict.source}|no valid bundles exist in registry`);

// The webhook reads an image's bundles and attestations from the registry on each verification, and a slow registry can
// take that past its call deadline. The cluster's controllers then ask again, so a one-off kubectl write does too; the
// refused write changed nothing. The last reply is returned for the caller to judge, whether or not it is a verdict.
export async function askForVerdict(ask, deadline, what, again = noVerdict) {
  let asks = 1, result = ask();
  while (again.test(result.stderr) && Date.now() < deadline) { await setTimeout(500); result = ask(); asks++; }
  if (asks > 1) console.log(`${what} was asked ${asks} times because the policy webhook gave no verdict`);
  return result;
}
