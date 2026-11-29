# SPDX-License-Identifier: LicenseRef-Proprietary
# Test-only, ephemeral issuer and keys.
set -eu
dir=$1
openssl=$2
cd "$dir"
"$openssl" req -new -x509 -newkey rsa:2048 -nodes -keyout root.key -out root.pem -days 1 -subj /CN=Test-TSA-Root -addext 'basicConstraints=critical,CA:TRUE' -addext 'keyUsage=critical,keyCertSign,cRLSign' >/dev/null 2>&1
"$openssl" req -new -newkey rsa:2048 -nodes -keyout signer.key -out signer.csr -subj /CN=Test-TSA >/dev/null 2>&1
cat > signer.ext <<'EXT'
basicConstraints=critical,CA:FALSE
keyUsage=critical,digitalSignature
extendedKeyUsage=critical,timeStamping
subjectKeyIdentifier=hash
authorityKeyIdentifier=keyid,issuer
EXT
"$openssl" x509 -req -in signer.csr -CA root.pem -CAkey root.key -CAcreateserial -out signer.pem -days 1 -extfile signer.ext >/dev/null 2>&1
echo 01 > serial
cat > tsa.cnf <<'CONF'
[tsa]
default_tsa=policy
[policy]
serial=serial
signer_cert=signer.pem
certs=root.pem
signer_key=signer.key
signer_digest=sha256
default_policy=1.2.3.4
digests=sha256
accuracy=secs:1
ordering=no
tsa_name=yes
ess_cert_id_chain=no
ess_cert_id_alg=sha256
CONF
printf '%s' 'Test-only professional record' > original
"$openssl" ts -query -sha256 -data original -cert -out request.tsq >/dev/null 2>&1
"$openssl" ts -reply -config tsa.cnf -queryfile request.tsq -token_out -out token.der >/dev/null 2>&1
