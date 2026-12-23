use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::io::{Read as _, Write as _};

include!(concat!(env!("OUT_DIR"), "/payload.rs"));

#[derive(Debug, Clone)]
pub struct ExtractedPayload {
    pub bytes: Vec<u8>,
    pub sha256: String,
    pub size: u64,
}

pub fn has_embedded_payload() -> bool {
    HAS_EMBEDDED_PAYLOAD
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(out, "{b:02x}");
    }
    out
}

pub fn deflate_compress(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    encoder
        .write_all(raw)
        .map_err(|e| format!("Deflate write failed: {e}"))?;
    encoder
        .finish()
        .map_err(|e| format!("Deflate finish failed: {e}"))
}

pub fn inflate_and_verify(
    compressed: &[u8],
    expected_sha256: &str,
    expected_size: u64,
) -> Result<Vec<u8>, String> {
    if compressed.is_empty() {
        return Err("Compressed payload is empty".to_string());
    }
    let mut decoder = DeflateDecoder::new(compressed);
    let mut out = Vec::with_capacity(expected_size.min(64 * 1024 * 1024) as usize);
    decoder
        .read_to_end(&mut out)
        .map_err(|e| format!("Failed to decompress payload: {e}"))?;

    let actual_size = out.len() as u64;
    if actual_size != expected_size {
        return Err(format!(
            "Payload size mismatch: expected {expected_size} bytes, got {actual_size} bytes"
        ));
    }

    let actual_sha = sha256_hex(&out);
    if !actual_sha.eq_ignore_ascii_case(expected_sha256) {
        return Err(format!(
            "Payload SHA-256 mismatch: expected {expected_sha256}, got {actual_sha}"
        ));
    }

    Ok(out)
}

pub fn extract_skive_exe() -> Result<ExtractedPayload, String> {
    if !HAS_EMBEDDED_PAYLOAD {
        return Err(
            "This setup binary does not contain embedded skive.exe / skive-cli.exe payloads"
                .to_string(),
        );
    }
    let bytes = inflate_and_verify(SKIVE_EXE_COMPRESSED, SKIVE_EXE_SHA256, SKIVE_EXE_SIZE)?;
    Ok(ExtractedPayload {
        bytes,
        sha256: SKIVE_EXE_SHA256.to_string(),
        size: SKIVE_EXE_SIZE,
    })
}

pub fn extract_skive_cli() -> Result<ExtractedPayload, String> {
    if !HAS_EMBEDDED_PAYLOAD {
        return Err(
            "This setup binary does not contain embedded skive.exe / skive-cli.exe payloads"
                .to_string(),
        );
    }
    let bytes = inflate_and_verify(SKIVE_CLI_COMPRESSED, SKIVE_CLI_SHA256, SKIVE_CLI_SIZE)?;
    Ok(ExtractedPayload {
        bytes,
        sha256: SKIVE_CLI_SHA256.to_string(),
        size: SKIVE_CLI_SIZE,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_inflate_and_verify_succeeds() {
        let raw = b"MZ-skive-binary-payload-verification-sample-0123456789abcdef".repeat(64);
        let compressed = deflate_compress(&raw).unwrap();
        let expected_sha = sha256_hex(&raw);
        let inflated = inflate_and_verify(&compressed, &expected_sha, raw.len() as u64).unwrap();
        assert_eq!(inflated, raw);
    }

    #[test]
    fn inflate_and_verify_rejects_corruption_and_mismatches() {
        let raw = b"skive-test-payload-integrity".repeat(16);
        let compressed = deflate_compress(&raw).unwrap();
        let sha = sha256_hex(&raw);

        assert!(inflate_and_verify(&[], &sha, raw.len() as u64).is_err());
        assert!(inflate_and_verify(&compressed, &sha, raw.len() as u64 + 1).is_err());
        assert!(inflate_and_verify(&compressed, &"0".repeat(64), raw.len() as u64).is_err());

        let mut damaged = compressed.clone();
        if let Some(last) = damaged.last_mut() {
            *last ^= 0xFF;
        }
        assert!(inflate_and_verify(&damaged, &sha, raw.len() as u64).is_err());
    }

    #[test]
    fn embedded_payloads_verify_when_staged() {
        if HAS_EMBEDDED_PAYLOAD {
            let gui = extract_skive_exe().unwrap();
            let cli = extract_skive_cli().unwrap();
            assert!(!gui.bytes.is_empty());
            assert!(!cli.bytes.is_empty());
            assert_eq!(gui.bytes.len() as u64, gui.size);
            assert_eq!(cli.bytes.len() as u64, cli.size);
        }
    }
}
