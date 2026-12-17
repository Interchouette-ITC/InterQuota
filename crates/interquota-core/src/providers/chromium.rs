//! Cookie decryption for Chromium-based desktop apps such as Claude Desktop.

use std::path::Path;

#[cfg(any(test, not(windows)))]
use aes::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7};
use sha2::{Digest, Sha256};

use crate::model::AccountStatus;
use crate::ports::{ChromiumCookie, ReadError, ReaderContext};

#[cfg(any(test, not(windows)))]
const SALT: &[u8] = b"saltysalt";
#[cfg(any(test, not(windows)))]
const IV: [u8; 16] = [b' '; 16];
/// Chromium 120+ prefixes cookie plaintext with a digest of the host.
const HOST_DIGEST_SCHEMA: i64 = 24;

/// Key material for one app's cookie store.
///
/// Each scheme is compiled on its platform and in tests, which cover all of them.
pub enum CookieKeys {
    /// Linux and macOS use AES-128-CBC keys for the `v10` and `v11` prefixes.
    #[cfg(any(test, not(windows)))]
    Cbc {
        v10: [u8; 16],
        v11: Option<[u8; 16]>,
    },
    /// Windows uses an AES-256-GCM key protected in `Local State`.
    #[cfg(any(test, windows))]
    Gcm([u8; 32]),
}

impl CookieKeys {
    /// Linux uses a fixed `v10` key and a keyring password for `v11`.
    #[cfg(any(test, not(any(target_os = "macos", windows))))]
    pub fn linux(password: Option<&[u8]>) -> Self {
        Self::Cbc {
            v10: derive(b"peanuts", 1),
            v11: password.map(|password| derive(password, 1)),
        }
    }

    /// macOS derives the `v10` key from the Keychain password with 1003 rounds.
    #[cfg(any(test, target_os = "macos"))]
    pub fn macos(password: &[u8]) -> Self {
        Self::Cbc {
            v10: derive(password, 1003),
            v11: None,
        }
    }

    /// Windows uses the 32-byte key unwrapped from `Local State`.
    #[cfg(any(test, windows))]
    pub fn windows(key: &[u8]) -> Option<Self> {
        key.try_into().ok().map(Self::Gcm)
    }

    /// Loads the cookie keys an app keeps in the platform keyring or its `Local State`.
    ///
    /// # Errors
    /// Returns [`AccountStatus::Unavailable`] when the keyring cannot be read or, on
    /// macOS and Windows, when the app's key is absent or cannot be unwrapped.
    pub fn load(
        context: &ReaderContext<'_>,
        application: &str,
        directory: &Path,
    ) -> Result<Self, ReadError> {
        #[cfg(windows)]
        {
            let _ = application;
            let state = context
                .files
                .read(&directory.join("Local State"))?
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                .ok_or(key_error())?;
            let wrapped = super::text(&state, &["os_crypt", "encrypted_key"])
                .and_then(|key| {
                    use base64::Engine as _;
                    base64::engine::general_purpose::STANDARD.decode(key).ok()
                })
                .ok_or(key_error())?;
            let wrapped = wrapped.strip_prefix(b"DPAPI").ok_or(key_error())?;
            let key = context.external.unprotect(wrapped)?.ok_or(key_error())?;
            Self::windows(&key).ok_or(key_error())
        }
        #[cfg(target_os = "macos")]
        {
            let _ = directory;
            let password = context
                .external
                .safe_storage_password(application)?
                .ok_or(key_error())?;
            Ok(Self::macos(trim_newline(&password)))
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = directory;
            let password = context.external.safe_storage_password(application)?;
            Ok(Self::linux(password.as_deref()))
        }
    }
}

#[cfg(target_os = "macos")]
fn trim_newline(bytes: &[u8]) -> &[u8] {
    bytes.strip_suffix(b"\n").unwrap_or(bytes)
}

#[cfg(any(windows, target_os = "macos"))]
const fn key_error() -> ReadError {
    ReadError::new(
        AccountStatus::Unavailable,
        "app encryption key cannot be read",
    )
}

const fn decrypt_error() -> ReadError {
    ReadError::new(AccountStatus::InvalidData, "app data cannot be decrypted")
}

#[cfg(any(test, not(windows)))]
fn derive(password: &[u8], rounds: u32) -> [u8; 16] {
    let mut key = [0; 16];
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(password, SALT, rounds, &mut key);
    key
}

/// Returns a cookie's plaintext value.
///
/// # Errors
/// Returns [`AccountStatus::InvalidData`] when the value has an unknown prefix,
/// fails to decrypt, lacks the host digest, or is not UTF-8.
pub fn decrypt(cookie: &ChromiumCookie, keys: &CookieKeys) -> Result<String, ReadError> {
    if cookie.encrypted.is_empty() {
        return Ok(cookie.value.clone());
    }
    let plain = decrypt_bytes(&cookie.encrypted, keys)?;
    let plain = if cookie.schema >= HOST_DIGEST_SCHEMA {
        let digest = Sha256::digest(cookie.host.as_bytes());
        plain
            .strip_prefix(digest.as_slice())
            .ok_or(decrypt_error())?
    } else {
        &plain
    };
    String::from_utf8(plain.to_vec()).map_err(|_| decrypt_error())
}

/// Decrypts a value sealed with Electron `safeStorage`, which shares the cookie scheme.
///
/// # Errors
/// Returns [`AccountStatus::InvalidData`] when the value has an unknown prefix,
/// fails to decrypt, or is not UTF-8.
pub fn decrypt_text(sealed: &[u8], keys: &CookieKeys) -> Result<String, ReadError> {
    String::from_utf8(decrypt_bytes(sealed, keys)?).map_err(|_| decrypt_error())
}

fn decrypt_bytes(sealed: &[u8], keys: &CookieKeys) -> Result<Vec<u8>, ReadError> {
    let (prefix, body) = sealed.split_at_checked(3).ok_or(decrypt_error())?;
    match (prefix, keys) {
        #[cfg(any(test, not(windows)))]
        (b"v10", CookieKeys::Cbc { v10, .. }) => decrypt_cbc(v10, body),
        #[cfg(any(test, not(windows)))]
        (b"v11", CookieKeys::Cbc { v11: Some(key), .. }) => decrypt_cbc(key, body),
        #[cfg(any(test, windows))]
        (b"v10", CookieKeys::Gcm(key)) => decrypt_gcm(key, body),
        _ => None,
    }
    .ok_or(decrypt_error())
}

#[cfg(any(test, not(windows)))]
fn decrypt_cbc(key: &[u8; 16], body: &[u8]) -> Option<Vec<u8>> {
    cbc::Decryptor::<aes::Aes128>::new(key.into(), &IV.into())
        .decrypt_padded_vec::<Pkcs7>(body)
        .ok()
}

#[cfg(any(test, windows))]
fn decrypt_gcm(key: &[u8; 32], body: &[u8]) -> Option<Vec<u8>> {
    use aes_gcm::aead::{Aead, KeyInit};
    let (nonce, sealed) = body.split_at_checked(12)?;
    let nonce: &[u8; 12] = nonce.try_into().ok()?;
    aes_gcm::Aes256Gcm::new(key.into())
        .decrypt(nonce.into(), sealed)
        .ok()
}

#[cfg(test)]
mod tests {
    use aes::cipher::{BlockModeEncrypt, KeyIvInit, block_padding::Pkcs7};
    use aes_gcm::aead::{Aead, KeyInit};
    use sha2::{Digest, Sha256};

    use super::{CookieKeys, IV, decrypt, derive};
    use crate::ports::ChromiumCookie;

    fn cookie(encrypted: Vec<u8>, schema: i64) -> ChromiumCookie {
        ChromiumCookie {
            host: ".claude.ai".to_owned(),
            value: String::new(),
            encrypted,
            schema,
        }
    }

    fn cbc(prefix: &[u8], key: &[u8; 16], plain: &[u8]) -> Vec<u8> {
        let mut sealed = prefix.to_vec();
        sealed.extend(
            cbc::Encryptor::<aes::Aes128>::new(key.into(), &IV.into())
                .encrypt_padded_vec::<Pkcs7>(plain),
        );
        sealed
    }

    fn with_digest(value: &str) -> Vec<u8> {
        let mut plain = Sha256::digest(b".claude.ai").to_vec();
        plain.extend(value.as_bytes());
        plain
    }

    #[test]
    fn linux_cookies_use_the_keyring_password_for_v11_and_a_fixed_key_for_v10() {
        let keys = CookieKeys::linux(Some(b"secret"));
        let v11 = cookie(cbc(b"v11", &derive(b"secret", 1), &with_digest("sid")), 24);
        assert_eq!(decrypt(&v11, &keys).unwrap(), "sid");
        let v10 = cookie(cbc(b"v10", &derive(b"peanuts", 1), b"old"), 23);
        assert_eq!(decrypt(&v10, &keys).unwrap(), "old");
        assert!(decrypt(&v11, &CookieKeys::linux(None)).is_err());
    }

    #[test]
    fn macos_cookies_use_the_keychain_password_with_1003_rounds() {
        let sealed = cbc(b"v10", &derive(b"secret", 1003), &with_digest("sid"));
        let keys = CookieKeys::macos(b"secret");
        assert_eq!(decrypt(&cookie(sealed, 24), &keys).unwrap(), "sid");
    }

    #[test]
    fn windows_cookies_use_aes_gcm_with_a_leading_nonce() {
        let key = [7; 32];
        let nonce = [9; 12];
        let mut sealed = b"v10".to_vec();
        sealed.extend(nonce);
        sealed.extend(
            aes_gcm::Aes256Gcm::new(&key.into())
                .encrypt(&nonce.into(), with_digest("sid").as_slice())
                .unwrap(),
        );
        let keys = CookieKeys::windows(&key).unwrap();
        assert_eq!(decrypt(&cookie(sealed.clone(), 24), &keys).unwrap(), "sid");
        sealed[20] ^= 1;
        assert!(decrypt(&cookie(sealed, 24), &keys).is_err());
    }

    #[test]
    fn a_digest_from_another_host_is_rejected() {
        let key = derive(b"peanuts", 1);
        let mut other = cookie(cbc(b"v10", &key, &with_digest("sid")), 24);
        other.host = "claude.ai".to_owned();
        assert!(decrypt(&other, &CookieKeys::linux(None)).is_err());
    }
}
