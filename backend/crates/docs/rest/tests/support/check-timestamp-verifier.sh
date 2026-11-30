# SPDX-License-Identifier: LicenseRef-Proprietary
set -eu
verifier=$1
issuer=$(command -v openssl)
fixtures=$(mktemp -d)
trap 'rm -rf "$fixtures"' EXIT
for authority in trusted other; do
    mkdir "$fixtures/$authority"
    sh "$(dirname "$0")/generate_ts.sh" "$fixtures/$authority" "$issuer"
done
cd "$fixtures/trusted"
digest=$("$issuer" dgst -sha256 -r original | cut -d' ' -f1)
"$verifier" "$PWD/root.pem" "$digest" < token.der > verified
grep -Fx 'Hash Algorithm: sha256' verified
grep -Fx 'Serial number: 0x02' verified
grep '^Time stamp: .* GMT$' verified
reject() {
    if "$verifier" "$1" "$2" < "$3"; then
        echo "unexpected timestamp verification success" >&2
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
