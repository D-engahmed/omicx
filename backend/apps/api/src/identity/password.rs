use std::sync::Arc;

use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Version};
use thiserror::Error;

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum PasswordError {
    #[error("password hashing failed")]
    HashingFailed,
}

#[derive(Clone)]
pub struct PasswordService {
    dummy_hash: Arc<String>,
}

impl PasswordService {
    pub fn new() -> Result<Self, PasswordError> {
        let dummy_hash = hash_password("OMICX dummy verification password 42")?;
        Ok(Self {
            dummy_hash: Arc::new(dummy_hash),
        })
    }

    pub fn hash_password(&self, password: &str) -> Result<String, PasswordError> {
        hash_password(password)
    }

    pub fn verify_password(&self, password: &str, stored_hash: &str) -> bool {
        let Ok(parsed) = PasswordHash::new(stored_hash) else {
            return false;
        };
        argon2()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    }

    /// Performs a real Argon2id verification against a dummy hash so unknown
    /// accounts do not take a visibly different login/registration path.
    pub fn verify_dummy(&self, password: &str) {
        let _ = self.verify_password(password, &self.dummy_hash);
    }
}

fn argon2() -> Argon2<'static> {
    Argon2::new(Algorithm::Argon2id, Version::V0x13, Default::default())
}

fn hash_password(password: &str) -> Result<String, PasswordError> {
    let salt = SaltString::generate(&mut OsRng);
    argon2()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|_| PasswordError::HashingFailed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argon2id_hashes_verify_and_never_contain_plaintext() {
        let service = PasswordService::new().unwrap();
        let hash = service.hash_password("Correct Password 42").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(!hash.contains("Correct Password 42"));
        assert!(service.verify_password("Correct Password 42", &hash));
        assert!(!service.verify_password("Wrong Password 42", &hash));
    }
}
