use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

const VAULT_MAGIC: &[u8; 9] = b"SKIVEVLT1";
const VAULT_SALT_LEN: usize = 16;
const VAULT_TAG_LEN: usize = 32;
const VAULT_DEFAULT_ITERS: u32 = 100_000;
const VAULT_MIN_ITERS: u32 = 1_000;
const VAULT_MAX_ITERS: u32 = 2_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadStatus {
    Ok,
    NotFound,
    DpapiMachineMismatch(String),
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredAntigravityAccount {
    pub id: String,
    pub label: String,
    pub email_display: Option<String>,
    pub refresh_token: String,
    pub cached_access_token: Option<String>,
    pub access_expires_at: Option<DateTime<Utc>>,
    pub cached_plan: Option<String>,
    pub cached_project: Option<String>,
    pub plan_fetched_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountsStore {
    pub antigravity: Vec<StoredAntigravityAccount>,
}

fn has_data_dir_override() -> bool {
    std::env::var_os("SKIVE_DATA_DIR")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("BRIM_DATA_DIR").filter(|v| !v.is_empty()))
        .is_some()
}

fn store_filename() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "accounts.dpapi"
    }
    #[cfg(not(target_os = "windows"))]
    {
        "accounts.json"
    }
}

impl AccountsStore {
    pub fn store_path() -> Option<PathBuf> {
        crate::config::AppConfig::app_data_dir().map(|d| d.join(store_filename()))
    }

    pub fn load_default() -> Self {
        Self::load_default_checked().0
    }

    pub fn load_default_checked() -> (Self, LoadStatus) {
        #[cfg(target_os = "macos")]
        {
            if let Some((store, status)) = macos_keychain_load_with_migration() {
                return (store, status);
            }
        }
        let Some(path) = Self::store_path() else {
            return (Self::default(), LoadStatus::NotFound);
        };
        if path.exists() {
            return Self::load_from_checked(&path);
        }
        if !has_data_dir_override() {
            for legacy_dir in crate::config::AppConfig::legacy_app_data_dirs() {
                let legacy = legacy_dir.join(store_filename());
                if legacy.exists() {
                    let (store, status) = Self::load_from_checked(&legacy);
                    if matches!(status, LoadStatus::Ok) && !store.antigravity.is_empty() {
                        // Non-destructive migration: re-seal into Skive dir without deleting legacy file.
                        let _ = store.save_to(&path);
                    }
                    return (store, status);
                }
            }
        }
        (Self::default(), LoadStatus::NotFound)
    }

    pub fn save_default(&self) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            if macos_keychain_save(self).is_ok() {
                return Ok(());
            }
            // If Keychain write fails and we fall back to accounts.json, clear stale Keychain data.
            let _ = crate::auth_discovery::delete_macos_keychain_secret(
                MACOS_KEYCHAIN_SERVICE,
                Some(MACOS_KEYCHAIN_ACCOUNT),
            );
        }
        let path = Self::store_path().ok_or_else(|| "Skive data dir unavailable".to_string())?;
        self.save_to(&path)
    }

    pub fn load_from(path: &Path) -> Self {
        Self::load_from_checked(path).0
    }

    pub fn load_from_checked(path: &Path) -> (Self, LoadStatus) {
        let raw = match fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return (Self::default(), LoadStatus::NotFound);
            }
            Err(e) => {
                return (Self::default(), LoadStatus::Error(format!("read store: {e}")));
            }
        };
        if raw.is_empty() {
            return (Self::default(), LoadStatus::NotFound);
        }
        #[cfg(target_os = "windows")]
        {
            match dpapi_unprotect(&raw) {
                Ok(plain) => match serde_json::from_slice::<Self>(&plain) {
                    Ok(store) => (store, LoadStatus::Ok),
                    Err(e) => (
                        Self::default(),
                        LoadStatus::Error(format!("parse accounts store: {e}")),
                    ),
                },
                Err(msg) => (Self::default(), classify_dpapi_error(msg)),
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            match serde_json::from_slice::<Self>(&raw) {
                Ok(store) => (store, LoadStatus::Ok),
                Err(e) => (
                    Self::default(),
                    LoadStatus::Error(format!("parse accounts store: {e}")),
                ),
            }
        }
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create store dir: {e}"))?;
        }
        if self.antigravity.is_empty() {
            let _ = fs::remove_file(path);
            return Ok(());
        }
        let plain = serde_json::to_vec(self).map_err(|e| format!("serialize accounts: {e}"))?;
        #[cfg(target_os = "windows")]
        let payload = dpapi_protect(&plain)?;
        #[cfg(not(target_os = "windows"))]
        let payload = plain;

        let tmp = path.with_extension("store.tmp");
        fs::write(&tmp, &payload).map_err(|e| format!("write temp store: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        fs::rename(&tmp, path).map_err(|e| format!("replace store: {e}"))?;
        Ok(())
    }

    pub fn upsert_antigravity(&mut self, account: StoredAntigravityAccount) {
        if let Some(existing) = self.antigravity.iter_mut().find(|a| a.id == account.id) {
            *existing = account;
        } else {
            self.antigravity.push(account);
        }
    }
}

#[cfg(target_os = "windows")]
fn classify_dpapi_error(msg: String) -> LoadStatus {
    let lower = msg.to_ascii_lowercase();
    if lower.contains("8009000b")
        || lower.contains("8007000d")
        || lower.contains("key not valid")
        || lower.contains("data is invalid")
        || lower.contains("specified state")
        || lower.contains("cryptunprotectdata")
    {
        LoadStatus::DpapiMachineMismatch(
            "DPAPI account store cannot be decrypted on this Windows profile/machine".to_string(),
        )
    } else {
        LoadStatus::Error(msg)
    }
}

#[cfg(target_os = "macos")]
const MACOS_KEYCHAIN_SERVICE: &str = "dev.gariqz.skive.accounts";
#[cfg(target_os = "macos")]
const MACOS_LEGACY_KEYCHAIN_SERVICE: &str = "dev.gariqz.brim.accounts";
#[cfg(target_os = "macos")]
const MACOS_KEYCHAIN_ACCOUNT: &str = "antigravity";

#[cfg(target_os = "macos")]
fn macos_keychain_load_with_migration() -> Option<(AccountsStore, LoadStatus)> {
    if let Some(raw) = crate::auth_discovery::read_macos_keychain_secret(
        MACOS_KEYCHAIN_SERVICE,
        Some(MACOS_KEYCHAIN_ACCOUNT),
    ) {
        return match serde_json::from_str::<AccountsStore>(&raw) {
            Ok(store) => Some((store, LoadStatus::Ok)),
            Err(_) => Some((
                AccountsStore::default(),
                LoadStatus::Error("corrupt Skive Keychain account payload".to_string()),
            )),
        };
    }
    if let Some(raw) = crate::auth_discovery::read_macos_keychain_secret(
        MACOS_LEGACY_KEYCHAIN_SERVICE,
        Some(MACOS_KEYCHAIN_ACCOUNT),
    ) {
        return match serde_json::from_str::<AccountsStore>(&raw) {
            Ok(store) => {
                if !store.antigravity.is_empty() {
                    let _ = macos_keychain_save(&store);
                }
                Some((store, LoadStatus::Ok))
            }
            Err(_) => Some((
                AccountsStore::default(),
                LoadStatus::Error("corrupt legacy Keychain account payload".to_string()),
            )),
        };
    }
    None
}

#[cfg(target_os = "macos")]
fn macos_keychain_save(store: &AccountsStore) -> Result<(), String> {
    if store.antigravity.is_empty() {
        let _ = crate::auth_discovery::delete_macos_keychain_secret(
            MACOS_KEYCHAIN_SERVICE,
            Some(MACOS_KEYCHAIN_ACCOUNT),
        );
        return Ok(());
    }
    let json = serde_json::to_string(store).map_err(|e| format!("serialize accounts: {e}"))?;
    if crate::auth_discovery::write_macos_keychain_secret(
        MACOS_KEYCHAIN_SERVICE,
        MACOS_KEYCHAIN_ACCOUNT,
        &json,
    ) {
        Ok(())
    } else {
        Err("macOS Keychain write failed".to_string())
    }
}

#[cfg(target_os = "windows")]
pub fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::LocalFree;
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    if plain.is_empty() {
        return Ok(Vec::new());
    }
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: plain.len() as u32,
        pbData: plain.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| format!("CryptProtectData: {e}"))?;

        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let vec = slice.to_vec();
        let _ = LocalFree(Some(windows::Win32::Foundation::HLOCAL(
            out_blob.pbData as *mut _,
        )));
        Ok(vec)
    }
}

#[cfg(target_os = "windows")]
pub fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::LocalFree;
    use windows::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    if cipher.is_empty() {
        return Ok(Vec::new());
    }
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: cipher.len() as u32,
        pbData: cipher.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| format!("CryptUnprotectData: {e}"))?;

        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let vec = slice.to_vec();
        let _ = LocalFree(Some(windows::Win32::Foundation::HLOCAL(
            out_blob.pbData as *mut _,
        )));
        Ok(vec)
    }
}

/// Fills `buf` using OS CSPRNG (`BCryptGenRandom` on Windows via dynamic load, `/dev/urandom` on Unix).
pub(crate) fn fill_random_bytes(buf: &mut [u8]) -> Result<(), String> {
    if buf.is_empty() {
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    {
        use std::ffi::c_void;
        use std::sync::OnceLock;
        use windows::core::{s, w};
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

        type BCryptGenRandomFn = unsafe extern "system" fn(*mut c_void, *mut u8, u32, u32) -> i32;
        const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;

        static FN_PTR: OnceLock<Result<BCryptGenRandomFn, String>> = OnceLock::new();
        let gen = FN_PTR
            .get_or_init(|| unsafe {
                let m = LoadLibraryW(w!("bcrypt.dll"))
                    .map_err(|e| format!("LoadLibraryW(bcrypt.dll): {e}"))?;
                let p = GetProcAddress(m, s!("BCryptGenRandom"))
                    .ok_or_else(|| "GetProcAddress(BCryptGenRandom) failed".to_string())?;
                Ok(std::mem::transmute::<_, BCryptGenRandomFn>(p))
            })
            .as_ref()
            .map_err(|e| e.clone())?;

        let status = unsafe {
            gen(
                std::ptr::null_mut(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if status == 0 {
            Ok(())
        } else {
            Err(format!("BCryptGenRandom failed (NTSTATUS 0x{status:08x})"))
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        use std::io::Read;
        let mut f = fs::File::open("/dev/urandom").map_err(|e| format!("open /dev/urandom: {e}"))?;
        f.read_exact(buf)
            .map_err(|e| format!("read /dev/urandom: {e}"))
    }
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    const BLOCK_SIZE: usize = 64;
    let mut k_block = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let hashed = Sha256::digest(key);
        k_block[..32].copy_from_slice(&hashed);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    let outer_digest = outer.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&outer_digest);
    out
}

fn pbkdf2_hmac_sha256(passphrase: &[u8], salt: &[u8], iterations: u32, out: &mut [u8]) {
    let mut block_idx = 1u32;
    let mut written = 0usize;
    let mut salt_block = Vec::with_capacity(salt.len() + 4);

    while written < out.len() {
        salt_block.clear();
        salt_block.extend_from_slice(salt);
        salt_block.extend_from_slice(&block_idx.to_be_bytes());

        let mut u = hmac_sha256(passphrase, &salt_block);
        let mut t = u;
        for _ in 1..iterations {
            u = hmac_sha256(passphrase, &u);
            for i in 0..32 {
                t[i] ^= u[i];
            }
        }
        let take = (out.len() - written).min(32);
        out[written..written + take].copy_from_slice(&t[..take]);
        written += take;
        block_idx += 1;
    }
}

fn xor_keystream_hmac_ctr(enc_key: &[u8; 32], salt: &[u8], input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut msg = Vec::with_capacity(salt.len() + 8);
    let mut counter = 0u64;
    let mut offset = 0usize;

    while offset < input.len() {
        msg.clear();
        msg.extend_from_slice(salt);
        msg.extend_from_slice(&counter.to_be_bytes());
        let stream = hmac_sha256(enc_key, &msg);
        let take = (input.len() - offset).min(32);
        for i in 0..take {
            out.push(input[offset + i] ^ stream[i]);
        }
        offset += take;
        counter = counter.wrapping_add(1);
    }
    out
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Exports `store` as a portable encrypted vault (`SKIVEVLT1` + salt + iters + ciphertext + HMAC-SHA256).
pub fn export_encrypted_vault(store: &AccountsStore, passphrase: &str) -> Result<Vec<u8>, String> {
    if passphrase.is_empty() {
        return Err("Vault passphrase cannot be empty".to_string());
    }
    let plain = serde_json::to_vec(store).map_err(|e| format!("serialize vault: {e}"))?;
    let mut salt = [0u8; VAULT_SALT_LEN];
    fill_random_bytes(&mut salt)?;

    let mut derived = [0u8; 64];
    pbkdf2_hmac_sha256(passphrase.as_bytes(), &salt, VAULT_DEFAULT_ITERS, &mut derived);
    let mut enc_key = [0u8; 32];
    let mut mac_key = [0u8; 32];
    enc_key.copy_from_slice(&derived[..32]);
    mac_key.copy_from_slice(&derived[32..]);

    let ciphertext = xor_keystream_hmac_ctr(&enc_key, &salt, &plain);

    let header_len = VAULT_MAGIC.len() + VAULT_SALT_LEN + 4;
    let mut out = Vec::with_capacity(header_len + ciphertext.len() + VAULT_TAG_LEN);
    out.extend_from_slice(VAULT_MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&VAULT_DEFAULT_ITERS.to_be_bytes());
    out.extend_from_slice(&ciphertext);

    let tag = hmac_sha256(&mac_key, &out);
    out.extend_from_slice(&tag);
    Ok(out)
}

/// Imports and authenticates a portable `SKIVEVLT1` encrypted vault.
pub fn import_encrypted_vault(bytes: &[u8], passphrase: &str) -> Result<AccountsStore, String> {
    if passphrase.is_empty() {
        return Err("Vault passphrase cannot be empty".to_string());
    }
    let header_len = VAULT_MAGIC.len() + VAULT_SALT_LEN + 4;
    if bytes.len() < header_len + VAULT_TAG_LEN {
        return Err("Encrypted vault payload is truncated".to_string());
    }
    if &bytes[..VAULT_MAGIC.len()] != VAULT_MAGIC {
        return Err("Invalid vault format header".to_string());
    }
    let salt_start = VAULT_MAGIC.len();
    let salt_end = salt_start + VAULT_SALT_LEN;
    let salt = &bytes[salt_start..salt_end];
    let iters = u32::from_be_bytes([
        bytes[salt_end],
        bytes[salt_end + 1],
        bytes[salt_end + 2],
        bytes[salt_end + 3],
    ]);
    if !(VAULT_MIN_ITERS..=VAULT_MAX_ITERS).contains(&iters) {
        return Err(format!("Unsupported vault KDF iteration count: {iters}"));
    }

    let mac_offset = bytes.len() - VAULT_TAG_LEN;
    let authenticated = &bytes[..mac_offset];
    let stored_tag = &bytes[mac_offset..];
    let ciphertext = &bytes[header_len..mac_offset];

    let mut derived = [0u8; 64];
    pbkdf2_hmac_sha256(passphrase.as_bytes(), salt, iters, &mut derived);
    let mut enc_key = [0u8; 32];
    let mut mac_key = [0u8; 32];
    enc_key.copy_from_slice(&derived[..32]);
    mac_key.copy_from_slice(&derived[32..]);

    let expected_tag = hmac_sha256(&mac_key, authenticated);
    if !constant_time_eq(&expected_tag, stored_tag) {
        return Err("Incorrect passphrase or corrupted vault".to_string());
    }

    let plain = xor_keystream_hmac_ctr(&enc_key, salt, ciphertext);
    serde_json::from_slice::<AccountsStore>(&plain)
        .map_err(|e| format!("deserialize vault accounts: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_store() -> AccountsStore {
        let mut store = AccountsStore::default();
        store.upsert_antigravity(StoredAntigravityAccount {
            id: "acc-1".to_string(),
            label: "Personal".to_string(),
            email_display: Some("dev@example.com".to_string()),
            refresh_token: "1//test-refresh".to_string(),
            cached_access_token: Some("ya29.test".to_string()),
            access_expires_at: Some(Utc::now()),
            cached_plan: Some("Google AI Pro".to_string()),
            cached_project: Some("proj-123".to_string()),
            plan_fetched_at: Some(Utc::now()),
        });
        store
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn dpapi_roundtrip_works_on_windows() {
        let secret = b"refresh_token_sample_12345";
        let enc = dpapi_protect(secret).expect("dpapi protect");
        assert_ne!(enc.as_slice(), secret);
        let dec = dpapi_unprotect(&enc).expect("dpapi unprotect");
        assert_eq!(dec.as_slice(), secret);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn corrupt_dpapi_file_reports_machine_mismatch() {
        let tmp = std::env::temp_dir().join("skive_dpapi_mismatch_test.dpapi");
        fs::write(&tmp, b"corrupt-or-foreign-machine-dpapi-blob").unwrap();
        let (loaded, status) = AccountsStore::load_from_checked(&tmp);
        assert!(loaded.antigravity.is_empty());
        assert!(matches!(status, LoadStatus::DpapiMachineMismatch(_)));
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn accounts_store_roundtrip_file() {
        let tmp = std::env::temp_dir().join("skive_accounts_roundtrip_test.store");
        let _ = fs::remove_file(&tmp);
        let store = sample_store();

        store.save_to(&tmp).unwrap();
        let (loaded, status) = AccountsStore::load_from_checked(&tmp);
        assert_eq!(status, LoadStatus::Ok);
        assert_eq!(loaded, store);

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn encrypted_vault_roundtrip_and_wrong_passphrase_rejection() {
        let store = sample_store();
        let blob = export_encrypted_vault(&store, "correct-horse-battery").unwrap();
        assert!(blob.starts_with(VAULT_MAGIC));
        assert!(!String::from_utf8_lossy(&blob).contains("1//test-refresh"));

        let decoded = import_encrypted_vault(&blob, "correct-horse-battery").unwrap();
        assert_eq!(decoded, store);

        let wrong_pw = import_encrypted_vault(&blob, "wrong-passphrase").unwrap_err();
        assert!(wrong_pw.contains("Incorrect passphrase"));

        let mut tampered = blob.clone();
        let mid = VAULT_MAGIC.len() + VAULT_SALT_LEN + 4;
        tampered[mid] ^= 0x01;
        assert!(import_encrypted_vault(&tampered, "correct-horse-battery").is_err());

        assert!(export_encrypted_vault(&store, "").is_err());
    }
}
