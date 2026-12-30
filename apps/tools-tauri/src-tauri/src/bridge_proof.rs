//! Proof that both ends of a call on 127.0.0.1 know the machine secret, without sending it.
//! Another program can take the port while Tools is closed, so Desk checks Tools first.
//!
//! The format is described in Electron's `src/bridge-proof.js`; `lot-names.js` in Desk has
//! the other end.

use parking_lot::Mutex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub const PATH_HELLO: &str = "/v1/hello";
pub const AUTH_HEADER: &str = "x-blackforest-bridge-auth";
pub const PROOF_HEADER: &str = "X-Blackforest-Bridge-Proof";
const MAX_AGE_MS: i64 = 60_000;
const MAX_NONCES: usize = 5_000;

/// Last step of the change: true refuses the secret itself and hides who is signed in on
/// `/health`. Turn it on when every desk has a Desk extension that uses the proof.
const REQUIRE_PROOF: bool = false;

pub fn proof_required() -> bool {
    match std::env::var("BF_BRIDGE_STRICT") {
        Ok(value) if !value.trim().is_empty() => value.trim() == "1",
        _ => REQUIRE_PROOF,
    }
}

fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > block.len() {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let pad = |with: u8| block.map(|byte| byte ^ with);
    let inner = Sha256::new().chain_update(pad(0x36)).chain_update(message).finalize();
    Sha256::new().chain_update(pad(0x5c)).chain_update(inner).finalize().into()
}

pub fn mac(secret: &str, lines: &[&str]) -> String {
    hex::encode(hmac_sha256(secret.as_bytes(), lines.join("\n").as_bytes()))
}

/// What a Labels server of this person answers to `GET /api/prove`.
pub fn labels_proof(secret: &str, address: &str, nonce: &str) -> String {
    mac(secret, &["bf-labels-1", "hello", address, nonce])
}

pub fn is_nonce(text: &str) -> bool {
    (32..=64).contains(&text.len()) && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn random_nonce() -> String {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes).expect("the system has random numbers");
    hex::encode(bytes)
}

/// Compares without telling through its time how much was right.
pub fn same_text(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |diff, (x, y)| diff | (x ^ y)) == 0
}

pub struct BridgeProof {
    /// Changes with every start: a request that an impostor caught is worth nothing once
    /// Tools has the port back.
    instance: String,
    used: Mutex<HashMap<String, i64>>,
}

impl Default for BridgeProof {
    fn default() -> Self {
        Self { instance: random_nonce(), used: Mutex::default() }
    }
}

pub struct SignedRequest<'a> {
    pub header: &'a str,
    pub address: &'a str,
    pub method: &'a str,
    pub target: &'a str,
    pub body: &'a [u8],
}

impl BridgeProof {
    pub fn hello(&self, secret: &str, address: &str, nonce: &str) -> Option<Value> {
        if secret.is_empty() || !is_nonce(nonce) {
            return None;
        }
        let proof = mac(secret, &["bf-bridge-1", "hello", address, nonce, &self.instance]);
        Some(json!({ "ok": true, "v": 1, "instance": self.instance, "proof": proof }))
    }

    /// The nonce of a request that is genuine, recent and new.
    pub fn accept(&self, secret: &str, request: &SignedRequest, now: i64) -> Option<String> {
        let parts: Vec<&str> = request.header.split(' ').collect();
        let ["v1", instance, time, nonce, presented] = parts[..] else {
            return None;
        };
        if secret.is_empty() || instance != self.instance || !is_nonce(nonce) {
            return None;
        }
        if (now - time.parse::<i64>().ok()?).abs() > MAX_AGE_MS {
            return None;
        }
        let body = hex::encode(Sha256::digest(request.body));
        let lines = [
            "bf-bridge-1", "request", request.address, instance, time, nonce, request.method,
            request.target, &body,
        ];
        if !same_text(presented, &mac(secret, &lines)) {
            return None;
        }
        let mut used = self.used.lock();
        used.retain(|_, seen| now - *seen <= 2 * MAX_AGE_MS);
        if used.len() >= MAX_NONCES || used.contains_key(nonce) {
            return None;
        }
        used.insert(nonce.to_string(), now);
        Some(nonce.to_string())
    }

    pub fn reply(&self, secret: &str, address: &str, nonce: &str, status: u16, body: &[u8]) -> String {
        let body = hex::encode(Sha256::digest(body));
        let status = status.to_string();
        mac(secret, &["bf-bridge-1", "reply", address, &self.instance, nonce, &status, &body])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc_4231() {
        assert_eq!(
            hex::encode(hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert_eq!(
            hex::encode(hmac_sha256(&[0xaa; 131], b"Test Using Larger Than Block-Size Key - Hash Key First")),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    /// The same values are checked in Electron's desk-bridge-proof test.
    #[test]
    fn tools_and_desk_compute_the_same_proofs() {
        let secret = "0123456789abcdef".repeat(4);
        let nonce = "ab".repeat(16);
        let proof = BridgeProof { instance: "cd".repeat(16), used: Mutex::default() };
        let address = "127.0.0.1:8788";
        assert_eq!(
            proof.hello(&secret, address, &nonce).unwrap()["proof"],
            "4e739604516e6815f6eff00d9e9db11c5ac17cfdc509a0699ad876f09655d88e"
        );
        assert_eq!(
            proof.reply(&secret, address, &nonce, 200, br#"{"ok":true}"#),
            "652086af1ddfaa0e1f1b9df04d36481fb2155c2285871d2998424bfb3a0bf2e3"
        );
        assert_eq!(
            labels_proof(&secret, "127.0.0.1:8080", &nonce),
            "797d5ebf8dfa8734ed3e17413a3c9e8f464081068c1a6d018c27bf3a501fad8c"
        );
        let now = 1_700_000_000_000;
        let mac = "3438b86dfcda5ed3a023c722d1a0e9ac6592fe27c22b73aedaa56888d12f9b09";
        let header = format!("v1 {} {now} {nonce} {mac}", proof.instance);
        let request = |address, body| SignedRequest {
            header: &header,
            address,
            method: "POST",
            target: "/v1/widget-session?x=1",
            body,
        };
        let body = "{\"a\":\"\u{e9}\"}".as_bytes();
        assert_eq!(proof.accept(&secret, &request(address, b"{}"), now), None);
        assert_eq!(proof.accept(&secret, &request("127.0.0.1:8789", body), now), None);
        assert_eq!(proof.accept(&secret, &request(address, body), now + MAX_AGE_MS + 1), None);
        assert_eq!(proof.accept("", &request(address, body), now), None);
        assert_eq!(proof.accept(&secret, &request(address, body), now), Some(nonce.clone()));
        assert_eq!(proof.accept(&secret, &request(address, body), now), None, "each request counts once");
        assert_eq!(BridgeProof::default().accept(&secret, &request(address, body), now), None);
        assert!(proof.hello(&secret, address, "hello").is_none());
    }
}
