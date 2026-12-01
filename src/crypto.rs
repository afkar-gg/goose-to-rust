use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use rand::RngCore;
use sha2::{Digest, Sha256};

#[allow(dead_code)]
fn derive_key(secret_key: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(secret_key.as_bytes());
    hasher.finalize().into()
}

/// Encrypts a secret identically to dcbot's AES-256-GCM format:
/// `enc:<iv_hex>:<tag_hex>:<ciphertext_hex>`.
#[allow(dead_code)]
pub fn encrypt_secret(plaintext: &str, secret_key: &str) -> String {
    if plaintext.is_empty() {
        return String::new();
    }
    if secret_key.is_empty() {
        return plaintext.to_string();
    }

    let key_bytes = derive_key(secret_key);
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key_bytes));

    let mut iv = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut iv);
    let nonce = Nonce::from_slice(&iv);

    let Ok(combined) = cipher.encrypt(nonce, plaintext.as_bytes()) else {
        return plaintext.to_string();
    };

    // aes-gcm appends the 16-byte authentication tag to the ciphertext.
    let split = combined.len().saturating_sub(16);
    let (ciphertext, tag) = combined.split_at(split);

    format!(
        "enc:{}:{}:{}",
        hex::encode(iv),
        hex::encode(tag),
        hex::encode(ciphertext)
    )
}

/// Decrypts `enc:<iv_hex>:<tag_hex>:<ciphertext_hex>`, returning the input
/// unchanged if it is unencrypted, missing a key, or fails authentication.
#[allow(dead_code)]
pub fn decrypt_secret(value: &str, secret_key: &str) -> String {
    if value.is_empty() || !value.starts_with("enc:") || secret_key.is_empty() {
        return value.to_string();
    }

    let parts: Vec<&str> = value.split(':').collect();
    if parts.len() != 4 {
        return value.to_string();
    }

    let (Ok(iv), Ok(tag), Ok(ciphertext)) = (
        hex::decode(parts[1]),
        hex::decode(parts[2]),
        hex::decode(parts[3]),
    ) else {
        return value.to_string();
    };

    if iv.len() != 12 || tag.len() != 16 {
        return value.to_string();
    }

    let key_bytes = derive_key(secret_key);
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key_bytes));
    let nonce = Nonce::from_slice(&iv);

    let mut combined = Vec::with_capacity(ciphertext.len() + tag.len());
    combined.extend_from_slice(&ciphertext);
    combined.extend_from_slice(&tag);

    match cipher.decrypt(nonce, combined.as_slice()) {
        Ok(plain) => String::from_utf8(plain).unwrap_or_else(|_| value.to_string()),
        Err(_) => value.to_string(),
    }
}

#[allow(dead_code)]
pub fn mask_api_key(key: &str) -> String {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return "none".to_string();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        return "****".to_string();
    }
    let prefix: String = chars[..4].iter().collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}...{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decrypts_node_golden_vector() {
        // Generated via Node.js crypto.createCipheriv('aes-256-gcm', sha256(key), iv)
        let golden = "enc:00112233445566778899aabb:e57c981272fb89dd20575e13cd30f5fa:6ec6d438f8f583cfc032598c8c7876978b47e0c112e12b62";
        assert_eq!(
            decrypt_secret(golden, "test-secret-key-123"),
            "gsk_golden_api_key_value"
        );
        // Wrong key returns original ciphertext without panicking, matching JS.
        assert_eq!(decrypt_secret(golden, "wrong-key"), golden);
    }

    #[test]
    fn round_trip_and_masking() {
        let key = "super-secret-byok";
        let secret = "sk-proj-1234567890abcdef";
        let enc = encrypt_secret(secret, key);
        assert!(enc.starts_with("enc:"));
        assert_eq!(decrypt_secret(&enc, key), secret);
        assert_eq!(encrypt_secret("", key), "");
        assert_eq!(encrypt_secret(secret, ""), secret);

        assert_eq!(mask_api_key(""), "none");
        assert_eq!(mask_api_key("12345678"), "****");
        assert_eq!(mask_api_key("gsk_abcdef1234"), "gsk_...1234");
    }
}
