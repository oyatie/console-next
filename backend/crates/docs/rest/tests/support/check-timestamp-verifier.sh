# SPDX-License-Identifier: LicenseRef-Proprietary
set -eu
target=$1
issuer=$(command -v openssl)
# Native image runners share their checkout with the Docker daemon.
fixtures=$(mktemp -d "$PWD/.timestamp-fixtures.XXXXXXXX")
if [ "$target" = --image ]; then
    image=$2
fi
trap 'rm -rf "$fixtures"' EXIT
verify() {
    if [ "$target" = --image ]; then
        docker run --rm -i --pull=never --read-only --network=none --cap-drop=ALL \
            --security-opt=no-new-privileges --mount "type=bind,src=$1,dst=/tsa.pem,readonly" \
            --entrypoint /app/console-verify-timestamp "$image" /tsa.pem "$2"
    else
        "$target" "$1" "$2"
    fi
}
for authority in trusted other; do
    mkdir "$fixtures/$authority"
    sh "$(dirname "$0")/generate_ts.sh" "$fixtures/$authority" "$issuer"
done
cd "$fixtures/trusted"
digest=$("$issuer" dgst -sha256 -r original | cut -d' ' -f1)
verify "$PWD/root.pem" "$digest" < token.der > verified
grep -Fx 'Hash Algorithm: sha256' verified
grep -Fx 'Serial number: 0x02' verified
grep '^Time stamp: .* GMT$' verified
reject() {
    status=0
    verify "$1" "$2" < "$3" || status=$?
    if [ "$status" -ne 1 ]; then
        echo "expected timestamp refusal, got exit $status" >&2
        exit 1
    fi
}
reject "$fixtures/other/root.pem" "$digest" token.der
reject "$PWD/root.pem" "$("$issuer" dgst -sha256 -r root.pem | cut -d' ' -f1)" token.der
reject "$PWD/root.pem" "$digest" original
cp token.der trailing
printf x >> trailing
reject "$PWD/root.pem" "$digest" trailing
# A valid signature and matching 32-byte imprint still require the SHA-256 OID.
sed 's/^digests=sha256$/digests=sha3-256/' tsa.cnf > other-digest.cnf
"$issuer" ts -query -sha3-256 -data original -cert -out other.tsq
"$issuer" ts -reply -config other-digest.cnf -queryfile other.tsq -token_out -out other.der
other_digest=$("$issuer" dgst -sha3-256 -r original | cut -d' ' -f1)
"$issuer" ts -verify -token_in -in other.der -digest "$other_digest" -CAfile root.pem
reject "$PWD/root.pem" "$other_digest" other.der
