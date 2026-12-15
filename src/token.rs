//! Token generation, token hashing and password hashing.

use std::sync::OnceLock;

use argon2::{
    password_hash::{rand_core::OsRng, rand_core::RngCore, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use sha2::{Digest, Sha256};

/// Prefix of application (publish) tokens.
pub const APP_PREFIX: &str = "app_";
/// Prefix of client (read/stream) tokens.
pub const CLIENT_PREFIX: &str = "cli_";

const TOKEN_LEN: usize = 32;
// Unambiguous alphanumerics (no 0/O, 1/l/I).
const CHARSET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";

/// Returns a random string of `len` characters from an unambiguous alphabet.
pub fn random_string(len: usize) -> String {
    // Rejection sampling keeps the distribution uniform.
    let limit = 256 - (256 % CHARSET.len());
    let mut out = String::with_capacity(len);
    let mut buf = [0u8; 64];
    while out.len() < len {
        OsRng.fill_bytes(&mut buf);
        for &b in &buf {
            if (b as usize) < limit {
                out.push(CHARSET[b as usize % CHARSET.len()] as char);
                if out.len() == len {
                    break;
                }
            }
        }
    }
    out
}

/// Generates a new token with the given prefix, e.g. `app_XXXX...`.
pub fn generate(prefix: &str) -> String {
    format!("{prefix}{}", random_string(TOKEN_LEN))
}

/// Tokens are high-entropy, so a fast SHA-256 is sufficient (and allows indexed lookups).
pub fn hash(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    let mut s = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
    }
    s
}

pub fn hash_password(password: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| anyhow::anyhow!("hashing password: {e}"))
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|parsed| Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok())
        .unwrap_or(false)
}

/// A hash to verify against when a user does not exist, so that response timing
/// does not reveal which user names are valid.
pub fn dummy_hash() -> &'static str {
    static DUMMY: OnceLock<String> = OnceLock::new();
    DUMMY.get_or_init(|| hash_password("herald-dummy-password").expect("hashing works"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_have_prefix_and_length() {
        let t = generate(APP_PREFIX);
        assert!(t.starts_with(APP_PREFIX));
        assert_eq!(t.len(), APP_PREFIX.len() + TOKEN_LEN);
        assert!(t[APP_PREFIX.len()..].bytes().all(|b| CHARSET.contains(&b)));
        assert_ne!(generate(APP_PREFIX), generate(APP_PREFIX));
    }

    #[test]
    fn token_hash_is_stable_hex() {
        assert_eq!(hash("abc"), hash("abc"));
        assert_eq!(hash("abc").len(), 64);
        assert_ne!(hash("abc"), hash("abd"));
    }

    #[test]
    fn password_roundtrip() {
        let h = hash_password("s3cret").unwrap();
        assert!(verify_password("s3cret", &h));
        assert!(!verify_password("wrong", &h));
        assert!(!verify_password("s3cret", "not-a-hash"));
    }
}
