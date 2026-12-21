use argon2::password_hash::rand_core::{OsRng, RngCore};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

/// Generates a URL-safe opaque token with 256 bits of cryptographically secure
/// randomness. The returned value is only ever sent to the client; persistence
/// stores only `sha256_base64(&token)`.
pub fn generate_opaque_token() -> String {
    let mut bytes = [0u8; 32];
    let mut rng = OsRng;
    rng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Hashes a high-entropy secret or identifier for storage/lookup. SHA-256 is
/// appropriate here because the input is random or high-entropy; passwords use
/// Argon2id instead.
pub fn sha256_base64(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_tokens_are_256_bit_url_safe_and_unique() {
        let first = generate_opaque_token();
        let second = generate_opaque_token();

        assert_eq!(first.len(), 43);
        assert_eq!(second.len(), 43);
        assert_ne!(first, second);
        assert!(
            first
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        );
    }

    #[test]
    fn lookup_hash_is_deterministic_and_never_contains_the_secret() {
        let token = "opaque-secret-token";
        let hash = sha256_base64(token);

        assert_eq!(hash, sha256_base64(token));
        assert_ne!(hash, token);
        assert_eq!(hash.len(), 43);
        assert!(!hash.contains(token));
    }
}
