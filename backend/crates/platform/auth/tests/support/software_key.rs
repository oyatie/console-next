// SPDX-License-Identifier: LicenseRef-Proprietary
//! A passkey for tests that reads and writes the JSON a browser does, for every algorithm the
//! server offers.
//!
//! The library's soft authenticator makes ES256 keys only, and signs with the same OpenSSL that
//! the server checks with. This one makes its key when the test runs, with another crypto library:
//! a changed OpenSSL cannot agree with itself here, and no private key lies in the repository.

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::KeySize;
use aws_lc_rs::signature::{
    ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair, RSA_PKCS1_SHA256, RsaKeyPair,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};

/// COSE numbers, as in `pubKeyCredParams`.
pub const ES256: i64 = -7;
pub const RS256: i64 = -257;

const PRESENT_AND_VERIFIED: u8 = 0x05;
const HOLDS_A_NEW_KEY: u8 = 0x40;

enum Signer {
    Es256(EcdsaKeyPair),
    Rs256(RsaKeyPair),
}

pub struct SoftwareKey {
    signer: Signer,
    id: [u8; 32],
    counter: u32,
    user_handle: Value,
}

impl SoftwareKey {
    pub fn new(algorithm: i64) -> Self {
        let signer = match algorithm {
            ES256 => {
                Signer::Es256(EcdsaKeyPair::generate(&ECDSA_P256_SHA256_ASN1_SIGNING).unwrap())
            }
            RS256 => Signer::Rs256(RsaKeyPair::generate(KeySize::Rsa2048).unwrap()),
            other => panic!("no test key signs with COSE algorithm {other}"),
        };
        Self {
            signer,
            id: aws_lc_rs::rand::generate(&SystemRandom::new())
                .unwrap()
                .expose(),
            counter: 0,
            user_handle: Value::Null,
        }
    }

    /// Answers a registration challenge as the server sent it (`{ publicKey }`).
    pub fn attest(&mut self, challenge: &Value) -> Value {
        self.user_handle = challenge["publicKey"]["user"]["id"].clone();
        let rp_id = &challenge["publicKey"]["rp"]["id"];
        let mut data = authenticator_data(rp_id, PRESENT_AND_VERIFIED | HOLDS_A_NEW_KEY, 0);
        data.extend([0; 16]); // no make or model
        data.extend(length(&self.id));
        data.extend(self.id);
        data.extend(self.public_key());
        // {"fmt": "none", "attStmt": {}, "authData": data}: what a browser hands over, Windows
        // Hello's included, when the server asks for no attestation.
        let mut object = b"\xA3\x63fmt\x64none\x67attStmt\xA0\x68authData\x59".to_vec();
        object.extend(length(&data));
        object.extend(data);
        self.credential(json!({
            "attestationObject": URL_SAFE_NO_PAD.encode(object),
            "clientDataJSON": URL_SAFE_NO_PAD.encode(client_data("webauthn.create", challenge)),
        }))
    }

    /// Answers a sign-in or step-up challenge as the server sent it (`{ publicKey }`).
    pub fn assert(&mut self, challenge: &Value) -> Value {
        self.counter += 1;
        let rp_id = &challenge["publicKey"]["rpId"];
        let data = authenticator_data(rp_id, PRESENT_AND_VERIFIED, self.counter);
        let client_data = client_data("webauthn.get", challenge);
        let mut signed = data.clone();
        signed.extend(digest(&SHA256, client_data.as_bytes()).as_ref());
        self.credential(json!({
            "authenticatorData": URL_SAFE_NO_PAD.encode(data),
            "clientDataJSON": URL_SAFE_NO_PAD.encode(client_data),
            "signature": URL_SAFE_NO_PAD.encode(self.sign(&signed)),
            "userHandle": self.user_handle,
        }))
    }

    fn credential(&self, response: Value) -> Value {
        let id = URL_SAFE_NO_PAD.encode(self.id);
        json!({ "type": "public-key", "id": id, "rawId": id, "response": response, "clientExtensionResults": {} })
    }

    fn sign(&self, message: &[u8]) -> Vec<u8> {
        let random = SystemRandom::new();
        match &self.signer {
            Signer::Es256(key) => key.sign(&random, message).unwrap().as_ref().to_vec(),
            Signer::Rs256(key) => {
                let mut signature = vec![0; key.public_modulus_len()];
                key.sign(&RSA_PKCS1_SHA256, &random, message, &mut signature)
                    .unwrap();
                signature
            }
        }
    }

    /// The COSE_Key map, in CBOR.
    fn public_key(&self) -> Vec<u8> {
        match &self.signer {
            Signer::Es256(key) => {
                // 0x04, then x and y.
                let (x, y) = key.public_key().as_ref()[1..].split_at(32);
                [
                    b"\xA5\x01\x02\x03\x26\x20\x01\x21\x58\x20",
                    x,
                    b"\x22\x58\x20",
                    y,
                ]
                .concat()
            }
            Signer::Rs256(key) => {
                let public = key.public_key();
                let modulus = public.modulus();
                let exponent = public.exponent();
                [
                    b"\xA4\x01\x03\x03\x39\x01\x00\x20\x59\x01\x00",
                    modulus.big_endian_without_leading_zero(),
                    b"\x21\x43",
                    exponent.big_endian_without_leading_zero(),
                ]
                .concat()
            }
        }
    }
}

fn length(bytes: &[u8]) -> [u8; 2] {
    u16::try_from(bytes.len()).unwrap().to_be_bytes()
}

fn authenticator_data(rp_id: &Value, flags: u8, counter: u32) -> Vec<u8> {
    let mut data = digest(&SHA256, rp_id.as_str().unwrap().as_bytes())
        .as_ref()
        .to_vec();
    data.push(flags);
    data.extend(counter.to_be_bytes());
    data
}

fn client_data(kind: &str, challenge: &Value) -> String {
    json!({
        "type": kind,
        "challenge": challenge["publicKey"]["challenge"],
        "origin": "https://auth.example.com",
        "crossOrigin": false,
    })
    .to_string()
}
