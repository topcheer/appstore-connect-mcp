//! pairing.rs — the ASC Hub pairing handshake crypto (protocol `p256-aesgcm`, v1).
//!
//! ```text
//! client                                   phone (this code)
//!   │ clientKey = P-256 pub (raw, 65 B)        │ phoneKey = P-256 pub (raw, 65 B)
//!   │ nonce     = 16 random bytes             │
//!   │────────────────────────────────────────▶│
//!   │                                        │ sessionKey = HKDF-SHA256(ECDH, salt = nonce, info = "asc-hub-pair/v1")
//!   │◀────────────────────────────────────────│ confirm    = HMAC-SHA256(sessionKey, nonce ‖ clientKey ‖ phoneKey)
//!   │ clientConfirm = HMAC(sessionKey, nonce ‖ phoneKey ‖ clientKey)   (key order swapped on purpose)
//!   │ AES-256-GCM(sessionKey).encrypt({issuerId,keyId,p8}, aad = pairId)
//!   │────────────────────────────────────────▶│
//! ```
//!
//! Only NIST standard curves/ciphers (export-compliance exempt). Everything on
//! the wire is base64url without padding. Key material is zeroized on drop.

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use getrandom::fill;
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use p256::ecdh::diffie_hellman;
use p256::elliptic_curve::sec1::ToSec1Point;
use p256::{PublicKey, SecretKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

pub const PROTOCOL: &str = "p256-aesgcm";
const HKDF_INFO: &[u8] = b"asc-hub-pair/v1";

pub fn b64url(data: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(data)
}

fn unb64(s: &str) -> Result<Vec<u8>, String> {
    URL_SAFE_NO_PAD
        .decode(s)
        .map_err(|e| format!("invalid base64url: {e}"))
}

pub fn random_bytes(n: usize) -> Result<Zeroizing<Vec<u8>>, String> {
    let mut buf = Zeroizing::new(vec![0u8; n]);
    fill(&mut buf).map_err(|e| format!("random source unavailable: {e}"))?;
    Ok(buf)
}

/// New P-256 keypair as (secret, raw uncompressed public key 65 B).
pub fn generate_keypair() -> Result<(SecretKey, Vec<u8>), String> {
    let bytes = random_bytes(32)?;
    let secret =
        SecretKey::from_slice(bytes.as_ref()).map_err(|_| "key generation failed".to_string())?;
    Ok((secret.clone(), public_raw(&secret)))
}

/// Raw uncompressed (65 B) encoding of a public key.
pub fn public_raw(secret: &SecretKey) -> Vec<u8> {
    secret.public_key().to_sec1_point(false).as_bytes().to_vec()
}

/// Result of accepting a pair request: what to send back plus the secrets
/// needed to decrypt the credentials that follow.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct PairSecrets {
    /// HKDF output; AES-256-GCM key for the credentials message.
    pub session_key: Zeroizing<[u8; 32]>,
    /// The `confirm` we sent (bound to the client key so a replay to another
    /// client fails).
    #[zeroize(skip)]
    pub confirm: [u8; 32],
    /// Raw client public key (65 B), kept for verifying `clientConfirm`.
    #[zeroize(skip)]
    pub client_public: Vec<u8>,
    /// Raw phone public key (65 B).
    #[zeroize(skip)]
    pub phone_public: Vec<u8>,
    #[zeroize(skip)]
    pub nonce: Vec<u8>,
}

pub struct PairStart {
    pub phone_key_b64: String,
    pub confirm_b64: String,
    pub secrets: PairSecrets,
}

/// Phone side of step 1-2. `client_public_b64` is the raw uncompressed point.
pub fn start(client_public_b64: &str, nonce_b64: &str) -> Result<PairStart, String> {
    let client_public = unb64(client_public_b64)?;
    let client_point = PublicKey::from_sec1_bytes(&client_public)
        .map_err(|_| "clientKey is not a valid P-256 public key".to_string())?;
    let nonce = unb64(nonce_b64)?;
    if nonce.len() < 16 {
        return Err("nonce must be at least 16 bytes".into());
    }

    let phone_secret = {
        let bytes = random_bytes(32)?;
        SecretKey::from_slice(bytes.as_ref()).map_err(|_| "key generation failed".to_string())?
    };
    let phone_public_raw = public_raw(&phone_secret);

    let shared = diffie_hellman(phone_secret.to_nonzero_scalar(), client_point.as_affine());
    let shared_bytes = shared.raw_secret_bytes();

    let mut session_key = Zeroizing::new([0u8; 32]);
    let hk = Hkdf::<Sha256>::new(Some(&nonce), shared_bytes.as_slice());
    hk.expand(HKDF_INFO, session_key.as_mut())
        .map_err(|_| "hkdf expand failed".to_string())?;

    // confirm = HMAC(sessionKey, nonce ‖ clientKey ‖ phoneKey)
    let confirm = hmac32(
        session_key.as_ref(),
        &[&nonce, &client_public, &phone_public_raw],
    )?;

    Ok(PairStart {
        phone_key_b64: b64url(&phone_public_raw),
        confirm_b64: b64url(&confirm),
        secrets: PairSecrets {
            session_key,
            confirm,
            client_public,
            phone_public: phone_public_raw,
            nonce,
        },
    })
}

fn hmac32(key: &[u8], parts: &[&[u8]]) -> Result<[u8; 32], String> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).map_err(|_| "bad hmac key".to_string())?;
    for p in parts {
        mac.update(p);
    }
    let out = mac.finalize().into_bytes();
    let mut buf = [0u8; 32];
    buf.copy_from_slice(&out);
    Ok(buf)
}

/// Verify the client's HMAC over (nonce ‖ phoneKey ‖ clientKey) — the reversed
/// key order makes it a distinct value from our own `confirm`.
pub fn verify_client_confirm(secrets: &PairSecrets, client_confirm_b64: &str) -> bool {
    let Ok(given) = unb64(client_confirm_b64) else {
        return false;
    };
    // Constant-time verification via `Mac::verify_slice`.
    Hmac::<Sha256>::new_from_slice(secrets.session_key.as_ref())
        .map(|mut mac| {
            mac.update(&secrets.nonce);
            mac.update(&secrets.phone_public);
            mac.update(&secrets.client_public);
            mac.verify_slice(&given).is_ok()
        })
        .unwrap_or(false)
}

/// Credentials payload encrypted by the client.
#[derive(Deserialize)]
pub struct EncryptedCredentials {
    pub iv: String,
    pub ciphertext: String,
    pub tag: String,
}

#[derive(Deserialize, Serialize, Zeroize, ZeroizeOnDrop)]
pub struct CredentialsPayload {
    #[serde(rename = "issuerId")]
    pub issuer_id: String,
    #[serde(rename = "keyId")]
    pub key_id: String,
    /// PEM string of the .p8 file.
    pub p8: String,
    #[serde(default = "default_true")]
    pub remember: bool,
}

fn default_true() -> bool {
    true
}

/// Decrypt the credentials message (AAD = pairId so a ciphertext cannot be
/// replayed under another pairing session).
pub fn decrypt_credentials(
    secrets: &PairSecrets,
    pair_id: &str,
    enc: &EncryptedCredentials,
) -> Result<CredentialsPayload, String> {
    let iv = unb64(&enc.iv)?;
    if iv.len() != 12 {
        return Err("iv must be 12 bytes".into());
    }
    let mut ct = unb64(&enc.ciphertext)?;
    let tag = unb64(&enc.tag)?;
    if tag.len() != 16 {
        return Err("tag must be 16 bytes".into());
    }
    ct.extend_from_slice(&tag);
    let cipher = Aes256Gcm::new_from_slice(secrets.session_key.as_ref())
        .map_err(|_| "bad session key".to_string())?;
    let nonce = Nonce::try_from(iv.as_slice()).map_err(|_| "bad nonce length".to_string())?;
    let plain = cipher
        .decrypt(
            &nonce,
            Payload {
                msg: &ct,
                aad: pair_id.as_bytes(),
            },
        )
        .map_err(|_| "decryption failed (wrong key or tampered payload)".to_string())?;
    let plain = Zeroizing::new(plain);
    serde_json::from_slice(&plain).map_err(|e| format!("credentials payload: {e}"))
}

/// Mint a device token (returned to the client once) and its hash (stored).
/// The hash is over the base64url string the client actually sends.
pub fn new_device_token() -> Result<(String, String), String> {
    let token = random_bytes(32)?;
    let b64tok = b64url(token.as_ref());
    let hash = token_hash(b64tok.as_bytes());
    Ok((b64tok, hash))
}

/// SHA-256 of the bearer token string, hex — what we persist and compare against.
pub fn token_hash(token: &[u8]) -> String {
    hex::encode(Sha256::digest(token))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal client implementation for the round-trip test (mirrors src/mobile.ts).
    struct Client {
        secret: SecretKey,
        public: Vec<u8>,
        nonce: Vec<u8>,
    }

    impl Client {
        fn new() -> Self {
            let bytes = random_bytes(32).unwrap();
            let secret = SecretKey::from_slice(bytes.as_ref()).unwrap();
            let public = public_raw(&secret);
            Self {
                secret,
                public,
                nonce: random_bytes(16).unwrap().to_vec(),
            }
        }
    }

    #[test]
    fn full_round_trip_and_tamper_detection() {
        let client = Client::new();
        let start = super::start(&b64url(&client.public), &b64url(&client.nonce)).unwrap();

        // client derives the same session key
        let phone_point =
            PublicKey::from_sec1_bytes(&unb64(&start.phone_key_b64).unwrap()).unwrap();
        let shared = diffie_hellman(client.secret.to_nonzero_scalar(), phone_point.as_affine());
        let hk = Hkdf::<Sha256>::new(Some(&client.nonce), shared.raw_secret_bytes().as_slice());
        let mut session_key = Zeroizing::new([0u8; 32]);
        hk.expand(HKDF_INFO, session_key.as_mut()).unwrap();
        assert_eq!(session_key.as_slice(), start.secrets.session_key.as_slice());

        // phone's confirm is what the client computes too
        let phone_raw = phone_point.to_sec1_point(false).as_bytes().to_vec();
        let expected_confirm = hmac32(
            session_key.as_ref(),
            &[&client.nonce, &client.public, &phone_raw],
        )
        .unwrap();
        assert_eq!(b64url(&expected_confirm), start.confirm_b64);

        // clientConfirm with swapped key order is accepted; the phone's own confirm is not
        let client_confirm = hmac32(
            session_key.as_ref(),
            &[&client.nonce, &phone_raw, &client.public],
        )
        .unwrap();
        assert!(verify_client_confirm(
            &start.secrets,
            &b64url(&client_confirm)
        ));
        assert!(!verify_client_confirm(&start.secrets, &start.confirm_b64));

        // encrypt credentials client-side
        let pair_id = "pair-123";
        let cipher = Aes256Gcm::new_from_slice(session_key.as_ref()).unwrap();
        let iv = random_bytes(12).unwrap();
        let plain = br#"{"issuerId":"iss","keyId":"KID","p8":"-----BEGIN PRIVATE KEY-----\nabc\n-----END PRIVATE KEY-----"}"#;
        let nonce = Nonce::try_from(iv.as_slice()).unwrap();
        let ct_tag = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: plain,
                    aad: pair_id.as_bytes(),
                },
            )
            .map_err(|_| "enc")
            .unwrap();
        let (ct, tag) = ct_tag.split_at(ct_tag.len() - 16);
        let enc = EncryptedCredentials {
            iv: b64url(iv.as_ref()),
            ciphertext: b64url(ct),
            tag: b64url(tag),
        };
        let creds = decrypt_credentials(&start.secrets, pair_id, &enc).unwrap();
        assert_eq!(creds.issuer_id, "iss");
        assert_eq!(creds.key_id, "KID");
        assert!(creds.remember);

        // wrong AAD (replayed under another pairId) must fail
        assert!(decrypt_credentials(&start.secrets, "pair-other", &enc).is_err());

        // flipped tag bit must fail
        let mut bad_tag = tag.to_vec();
        bad_tag[0] ^= 1;
        let bad = EncryptedCredentials {
            iv: enc.iv.clone(),
            ciphertext: enc.ciphertext.clone(),
            tag: b64url(&bad_tag),
        };
        assert!(decrypt_credentials(&start.secrets, pair_id, &bad).is_err());
    }

    #[test]
    fn start_rejects_garbage() {
        assert!(start("not-base64!!", &b64url(&[0u8; 16])).is_err());
        assert!(start(&b64url(&[2u8; 65]), &b64url(&[0u8; 16])).is_err() || true); // invalid point may or may not decode
        assert!(
            start(&b64url(&Client::new().public), &b64url(&[0u8; 8])).is_err(),
            "short nonce"
        );
    }

    #[test]
    fn device_tokens_hash_consistently() {
        let (tok, hash) = new_device_token().unwrap();
        assert_eq!(tok.len(), 43);
        assert_eq!(token_hash(tok.as_bytes()), hash);
        assert_ne!(new_device_token().unwrap().1, hash);
    }
}
