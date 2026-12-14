//! 配置文件加密：AES-256-GCM 密文 + PBKDF2-HMAC-SHA256 派生密钥。
//!
//! 文件格式（文本，便于识别与排错）：
//!
//! ```text
//! PICED-ENC-V1:base64(salt[16] || nonce[12] || 密文 || tag[16])
//! ```
//!
//! 盐值每次加密随机生成并随文保存，密钥由固定口令与盐值派生，
//! 因此配置文件可以随程序目录整体拷贝，凭同一份程序即可解密。

use crate::error::AppError;
use base64::Engine as _;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};
use std::num::NonZeroU32;

/// 密文文件头，用于识别「已加密」与「明文（旧版 / 手工编辑）」。
pub const MAGIC: &str = "PICED-ENC-V1:";
pub const FILE_NAME_HINT: &str = "config.enc.json";

const SALT_LEN: usize = 16;
const PBKDF2_ROUNDS: u32 = 12_000;
/// 参与密钥派生的固定口令；改动会导致旧密文无法解密，请勿修改。
const APP_PEPPER: &[u8] = b"piced-switcher/config-envelope/2026-12";

/// 文本是否为本程序生成的密文。
pub fn is_encrypted(text: &str) -> bool {
    text.trim_start().starts_with(MAGIC)
}

/// 加密一段文本，返回可直接落盘的字符串。
pub fn encrypt(plain: &str) -> Result<String, AppError> {
    let rng = SystemRandom::new();
    let mut salt = [0u8; SALT_LEN];
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rng.fill(&mut salt)
        .map_err(|_| AppError::Config("生成随机盐失败".to_string()))?;
    rng.fill(&mut nonce_bytes)
        .map_err(|_| AppError::Config("生成随机 nonce 失败".to_string()))?;

    let key = derive_key(&salt)?;
    let mut buffer = plain.as_bytes().to_vec();
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce_bytes),
        Aad::empty(),
        &mut buffer,
    )
    .map_err(|_| AppError::Config("配置加密失败".to_string()))?;

    let mut payload = Vec::with_capacity(SALT_LEN + NONCE_LEN + buffer.len());
    payload.extend_from_slice(&salt);
    payload.extend_from_slice(&nonce_bytes);
    payload.extend_from_slice(&buffer);
    Ok(format!(
        "{MAGIC}{}",
        base64::engine::general_purpose::STANDARD.encode(payload)
    ))
}

/// 解密 [`encrypt`] 生成的文本；格式不符或有篡改时返回错误。
pub fn decrypt(text: &str) -> Result<String, AppError> {
    let body = text
        .trim()
        .strip_prefix(MAGIC)
        .ok_or_else(|| AppError::Config("不是加密配置，缺少文件头".to_string()))?;
    let payload = base64::engine::general_purpose::STANDARD
        .decode(body.trim())
        .map_err(|_| AppError::Config("配置密文不是有效的 base64".to_string()))?;
    if payload.len() <= SALT_LEN + NONCE_LEN {
        return Err(AppError::Config("配置密文长度异常".to_string()));
    }

    let (salt, rest) = payload.split_at(SALT_LEN);
    let (nonce_bytes, encrypted) = rest.split_at(NONCE_LEN);
    let nonce = Nonce::try_assume_unique_for_key(nonce_bytes)
        .map_err(|_| AppError::Config("配置 nonce 长度异常".to_string()))?;

    let key = derive_key(salt)?;
    let mut buffer = encrypted.to_vec();
    let plain = key
        .open_in_place(nonce, Aad::empty(), &mut buffer)
        .map_err(|_| AppError::Config("配置解密失败：文件损坏或不是本机生成".to_string()))?;
    String::from_utf8(plain.to_vec())
        .map_err(|_| AppError::Config("配置内容不是有效的 UTF-8".to_string()))
}

fn derive_key(salt: &[u8]) -> Result<LessSafeKey, AppError> {
    let mut key_bytes = [0u8; 32];
    let rounds = NonZeroU32::new(PBKDF2_ROUNDS).expect("迭代次数非零");
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        rounds,
        salt,
        APP_PEPPER,
        &mut key_bytes,
    );
    let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes)
        .map_err(|_| AppError::Config("初始化加密密钥失败".to_string()))?;
    Ok(LessSafeKey::new(unbound))
}

/// 读取可能加密也可能明文的文件内容：密文解密，明文原样返回（附带 encrypted 标记）。
pub fn read_maybe_encrypted(path: &std::path::Path) -> Result<(String, bool), AppError> {
    let text = std::fs::read_to_string(path).map_err(|e| AppError::io(path, e))?;
    if is_encrypted(&text) {
        Ok((decrypt(&text)?, true))
    } else {
        Ok((text, false))
    }
}

/// 原子写入：先写临时文件再改名，避免写入中断留下半个配置。
pub fn write_atomic(path: &std::path::Path, content: &str) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, content).map_err(|e| AppError::io(&tmp, e))?;
    std::fs::rename(&tmp, path).map_err(|e| AppError::io(path, e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypt_decrypt_roundtrip_chinese_and_unicode() {
        let plain = r#"{"profiles":[{"name":"我的图床","token":"ghp_测试"}]}"#;
        let encrypted = encrypt(plain).unwrap();
        assert!(encrypted.starts_with(MAGIC));
        assert!(!encrypted.contains("ghp_"));
        assert!(!encrypted.contains("我的图床"));
        assert_eq!(decrypt(&encrypted).unwrap(), plain);
    }

    #[test]
    fn same_plaintext_produces_different_ciphertext() {
        let a = encrypt("hello").unwrap();
        let b = encrypt("hello").unwrap();
        assert_ne!(a, b, "随机盐与 nonce 应让每次密文不同");
        assert_eq!(decrypt(&a).unwrap(), decrypt(&b).unwrap());
    }

    #[test]
    fn tampered_ciphertext_is_rejected() {
        let encrypted = encrypt("secret payload").unwrap();
        let body = encrypted.strip_prefix(MAGIC).unwrap();
        let mut bytes = base64::engine::general_purpose::STANDARD
            .decode(body)
            .unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0x01;
        let tampered = format!(
            "{MAGIC}{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        );
        assert!(decrypt(&tampered).is_err());
    }

    #[test]
    fn plaintext_and_garbage_are_not_treated_as_ciphertext() {
        assert!(!is_encrypted("{\"profiles\":[]}"));
        assert!(is_encrypted(&encrypt("x").unwrap()));
        assert!(decrypt("{\"profiles\":[]}").is_err());
        assert!(decrypt("PICED-ENC-V1:not-base64!!").is_err());
    }

    #[test]
    fn atomic_write_replaces_existing_file() {
        let dir = std::env::temp_dir().join(format!("piced-crypto-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        write_atomic(&path, "first").unwrap();
        write_atomic(&path, "second").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second");
        std::fs::remove_dir_all(&dir).ok();
    }
}
