#!/usr/bin/env bash
# SPDX-License-Identifier: LicenseRef-Proprietary
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
image=$(jq -er .images.seaweed "$repo/deploy/versions.json")
config=$(mktemp -d)
container=
cleanup() {
  if [[ -n "$container" ]]; then
    if [[ "$1" != 0 ]]; then docker logs --tail 200 "$container" >&2 || true; fi
    docker rm -fv "$container" >/dev/null
  fi
  rm -f "$config/config.json"
  rmdir "$config"
}
trap 'cleanup $?' EXIT

export AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY CONSOLE_STORAGE_TEST_S3_ENDPOINT
AWS_ACCESS_KEY_ID=$(node -p 'crypto.randomUUID()')
AWS_SECRET_ACCESS_KEY=$(node -p 'crypto.randomUUID()')
if [[ "${GITHUB_ACTIONS:-}" == true ]]; then
  echo "::add-mask::$AWS_SECRET_ACCESS_KEY"
fi
jq -n '{identities:[{name:"test",credentials:[{accessKey:env.AWS_ACCESS_KEY_ID,secretKey:env.AWS_SECRET_ACCESS_KEY}],actions:["Admin","Read","Write","List","Tagging"]}]}' > "$config/config.json"
container=$(docker create --hostname console-objects -p 127.0.0.1::8333 --entrypoint /usr/bin/weed "$image" \
  server -ip=console-objects -ip.bind=0.0.0.0 -dir=/data -volume.max=0 -master.volumeSizeLimitMB=64 -s3 -s3.config=/run/s3/config.json)
docker cp "$config" "$container:/run/s3"
docker start "$container" >/dev/null
address=$(docker port "$container" 8333/tcp)
CONSOLE_STORAGE_TEST_S3_ENDPOINT="http://$address"
curl --fail --silent --show-error --retry 30 --retry-all-errors --retry-delay 1 --max-time 3 "$CONSOLE_STORAGE_TEST_S3_ENDPOINT/status" >/dev/null
"$@"
