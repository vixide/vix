//! Compute SHA-256, SHA-512, MD5, and CRC-32 checksums of text, returned as
//! lowercase hex.
//!
//! Vix's Tools → Checksum submenu hashes the selection (or, with no selection,
//! the whole buffer) and replaces it with the digest. The functions here take
//! the text as UTF-8 bytes and return the digest as a lowercase hexadecimal
//! string — 64 characters for SHA-256, 128 for SHA-512, 32 for MD5, 8 for
//! CRC-32. MD5 and CRC-32 are here for compatibility with legacy tooling that
//! still expects them, not because either is cryptographically sound.
//!
//! Owning spec: `crates/vix-checksum-tool/spec/index.md`.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use sha2::{Digest, Sha256, Sha512};

/// SHA-256 digest of `text` (UTF-8 bytes) as a 64-character lowercase hex string.
///
/// # Examples
///
/// ```
/// assert_eq!(
///     vix_checksum_tool::sha256_hex("abc"),
///     "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
/// );
/// ```
#[must_use]
pub fn sha256_hex(text: &str) -> String {
    to_hex(&Sha256::digest(text.as_bytes()))
}

/// SHA-256 digest of `bytes` as a 64-character lowercase hex string.
///
/// # Examples
///
/// ```
/// use vix_checksum_tool::{sha256_hex, sha256_hex_of_bytes};
/// assert_eq!(sha256_hex_of_bytes(b"abc"), sha256_hex("abc"));
/// ```
#[must_use]
pub fn sha256_hex_of_bytes(bytes: &[u8]) -> String {
    to_hex(&Sha256::digest(bytes))
}

/// SHA-512 digest of `text` (UTF-8 bytes) as a 128-character lowercase hex string.
#[must_use]
pub fn sha512_hex(text: &str) -> String {
    to_hex(&Sha512::digest(text.as_bytes()))
}

/// MD5 digest of `text` (UTF-8 bytes) as a 32-character lowercase hex string.
#[must_use]
pub fn md5_hex(text: &str) -> String {
    // Imported locally: MD5 is the odd one out and kept visibly separate.
    use md5::Md5;
    to_hex(&Md5::digest(text.as_bytes()))
}

/// CRC-32 (IEEE) checksum of `text` (UTF-8 bytes) as an 8-character lowercase hex.
///
/// Zero-padded to 8 characters, so small checksums keep their leading zeros.
#[must_use]
pub fn crc32_hex(text: &str) -> String {
    let mut h = crc32fast::Hasher::new();
    h.update(text.as_bytes());
    format!("{:08x}", h.finalize())
}

/// Render bytes as a lowercase hex string (two characters per byte).
#[expect(clippy::expect_used, reason = "a nibble is always below 16")]
fn to_hex(bytes: &[u8]) -> String {
    let mut s = // TOOL-F1: the capacity is only a hint, so an unrepresentable size is 0.
    String::with_capacity(bytes.len().checked_mul(2).unwrap_or(0));
    for b in bytes {
        s.push(char::from_digit(u32::from(b >> 4), 16).expect("nibble"));
        s.push(char::from_digit(u32::from(b & 0x0f), 16).expect("nibble"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known_vectors() {
        // Standard NIST test vectors.
        assert_eq!(
            sha256_hex(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn sha512_known_vectors() {
        assert_eq!(
            sha512_hex(""),
            "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce\
             47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e"
        );
        assert_eq!(
            sha512_hex("abc"),
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
             2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
        );
    }

    #[test]
    fn digest_lengths() {
        assert_eq!(sha256_hex("vix").len(), 64);
        assert_eq!(sha512_hex("vix").len(), 128);
    }

    #[test]
    fn md5_known_vector() {
        assert_eq!(md5_hex(""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex("abc"), "900150983cd24fb0d6963f7d28e17f72");
    }

    #[test]
    fn crc32_known_vector() {
        // CRC-32/IEEE of "123456789" is 0xCBF43926.
        assert_eq!(crc32_hex("123456789"), "cbf43926");
        assert_eq!(crc32_hex("").len(), 8);
    }
}
