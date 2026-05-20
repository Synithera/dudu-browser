use crate::profile::manager::ProfileManager;
use crate::profile::BrowserProfile;
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

/// Chromium cookie decryption support for reading existing encrypted cookies.
/// Writes always go through the plaintext `value` column (see `write_chrome_cookies`),
/// so no encryption path is needed here — Chromium reads plaintext when
/// `encrypted_value` is empty, regardless of what other cookies store.
pub mod chrome_decrypt {
  #[cfg(not(target_os = "windows"))]
  use aes::cipher::{block_padding::Pkcs7, BlockModeDecrypt, KeyIvInit};
  #[cfg(target_os = "windows")]
  use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
  };
  #[cfg(target_os = "windows")]
  use base64::{engine::general_purpose::STANDARD, Engine as _};
  #[cfg(not(target_os = "windows"))]
  use ring::pbkdf2;
  #[cfg(target_os = "windows")]
  use serde::Deserialize;
  use sha2::{Digest, Sha256};
  #[cfg(not(target_os = "windows"))]
  use std::num::NonZeroU32;
  use std::path::Path;

  #[cfg(not(target_os = "windows"))]
  type Aes128CbcDec = cbc::Decryptor<aes::Aes128>;

  /// PBKDF2 iteration count for deriving the AES key from the password stored
  /// in `os_crypt_key`. Must match Chromium's `OSCryptImpl` on each platform:
  /// macOS uses 1003 iterations, Linux uses 1. Getting this wrong produces a
  /// different AES key → silent decryption failure → empty cookie values.
  /// See `components/os_crypt/sync/os_crypt_{mac.mm,linux.cc}` in Chromium.
  #[cfg(all(not(target_os = "windows"), target_os = "macos"))]
  const PBKDF2_ITERATIONS: u32 = 1003;
  #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
  const PBKDF2_ITERATIONS: u32 = 1;

  #[cfg(not(target_os = "windows"))]
  const LEGACY_KEY_LEN: usize = 16; // AES-128
  #[cfg(target_os = "windows")]
  const WINDOWS_KEY_LEN: usize = 32; // AES-256
  #[cfg(not(target_os = "windows"))]
  const SALT: &[u8] = b"saltysalt";
  #[cfg(not(target_os = "windows"))]
  const IV: [u8; 16] = [b' '; 16]; // 16 spaces
  const HOST_HASH_LEN: usize = 32; // SHA-256 output length

  #[cfg(not(target_os = "windows"))]
  fn derive_key(password: &[u8]) -> [u8; LEGACY_KEY_LEN] {
    let mut key = [0u8; LEGACY_KEY_LEN];
    // Using ring::pbkdf2 instead of the `pbkdf2` crate to avoid digest
    // version conflicts between sha1 0.11 (digest 0.11) and pbkdf2 0.12
    // (digest 0.10). ring's implementation is self-contained.
    pbkdf2::derive(
      pbkdf2::PBKDF2_HMAC_SHA1,
      NonZeroU32::new(PBKDF2_ITERATIONS).expect("iterations must be non-zero"),
      SALT,
      password,
      &mut key,
    );
    key
  }

  fn strip_integrity_prefix(decrypted: &[u8], host_key: &str) -> Option<String> {
    if decrypted.len() >= HOST_HASH_LEN {
      let expected: [u8; HOST_HASH_LEN] = Sha256::digest(host_key.as_bytes()).into();
      if decrypted[..HOST_HASH_LEN] == expected {
        return String::from_utf8(decrypted[HOST_HASH_LEN..].to_vec()).ok();
      }
    }

    String::from_utf8(decrypted.to_vec()).ok()
  }

  #[cfg(not(target_os = "windows"))]
  fn decrypt_legacy_cookie(encrypted: &[u8], host_key: &str, key: &[u8]) -> Option<String> {
    if encrypted.len() < 3 {
      return None;
    }

    let prefix = &encrypted[..3];
    if prefix != b"v10" && prefix != b"v11" {
      return None;
    }

    let ciphertext = &encrypted[3..];
    if ciphertext.is_empty() {
      return Some(String::new());
    }

    let key: [u8; LEGACY_KEY_LEN] = key.try_into().ok()?;
    let mut buf = ciphertext.to_vec();
    let decrypted = Aes128CbcDec::new((&key).into(), &IV.into())
      .decrypt_padded::<Pkcs7>(&mut buf)
      .ok()?;

    strip_integrity_prefix(decrypted, host_key)
  }

  #[cfg(not(target_os = "windows"))]
  pub fn get_encryption_key(profile_data_path: &Path) -> Option<Vec<u8>> {
    let key_file = profile_data_path.join("os_crypt_key");
    log::info!(
      "Cookie decrypt: reading legacy key from {}",
      key_file.display()
    );
    // Read as raw bytes and do NOT trim — Chromium's `ReadFileToString`
    // passes the exact file contents to `Pbkdf2(file_contents)`. Any
    // normalisation we do here would produce a different derived key.
    let contents = std::fs::read(&key_file).ok()?;
    if contents.is_empty() {
      log::warn!("Cookie decrypt: legacy key file is empty");
      return None;
    }
    log::info!(
      "Cookie decrypt: legacy key file loaded ({} bytes)",
      contents.len()
    );
    Some(derive_key(&contents).to_vec())
  }

  #[cfg(target_os = "windows")]
  #[derive(Debug, Deserialize)]
  struct LocalState {
    os_crypt: Option<LocalStateOsCrypt>,
  }

  #[cfg(target_os = "windows")]
  #[derive(Debug, Deserialize)]
  struct LocalStateOsCrypt {
    encrypted_key: Option<String>,
  }

  #[cfg(target_os = "windows")]
  fn decrypt_dpapi_blob(encrypted: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
      CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    if encrypted.is_empty() {
      return None;
    }

    let input = CRYPT_INTEGER_BLOB {
      cbData: encrypted.len() as u32,
      pbData: encrypted.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
      cbData: 0,
      pbData: std::ptr::null_mut(),
    };

    let ok = unsafe {
      CryptUnprotectData(
        &input,
        None,
        None,
        None,
        None,
        CRYPTPROTECT_UI_FORBIDDEN,
        &mut output,
      )
      .is_ok()
    };

    if !ok {
      return None;
    }

    let bytes =
      unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    unsafe {
      let _ = LocalFree(Some(HLOCAL(output.pbData as *mut _)));
    }
    Some(bytes)
  }

  #[cfg(target_os = "windows")]
  fn read_windows_local_state_key(profile_data_path: &Path) -> Option<Vec<u8>> {
    let local_state_path = profile_data_path.join("Local State");
    log::info!(
      "Cookie decrypt: reading Windows Local State key from {}",
      local_state_path.display()
    );
    let content = std::fs::read_to_string(&local_state_path).ok()?;
    let state: LocalState = serde_json::from_str(&content).ok()?;
    let encrypted_key_b64 = state.os_crypt?.encrypted_key?;
    let mut encrypted_key = STANDARD.decode(encrypted_key_b64).ok()?;
    if encrypted_key.starts_with(b"DPAPI") {
      encrypted_key.drain(..5);
    }
    log::info!(
      "Cookie decrypt: Windows encrypted key loaded ({} bytes after DPAPI prefix strip)",
      encrypted_key.len()
    );
    decrypt_dpapi_blob(&encrypted_key)
  }

  #[cfg(target_os = "windows")]
  fn read_windows_os_crypt_key(profile_data_path: &Path) -> Option<Vec<u8>> {
    let key_file = profile_data_path.join("os_crypt_key");
    log::info!(
      "Cookie decrypt: reading Windows os_crypt_key fallback from {}",
      key_file.display()
    );
    let contents = std::fs::read_to_string(&key_file).ok()?;
    let contents = contents.trim();
    if contents.is_empty() {
      log::warn!("Cookie decrypt: Windows os_crypt_key file is empty");
      return None;
    }

    let decoded = STANDARD.decode(contents).ok()?;
    if decoded.len() != WINDOWS_KEY_LEN {
      log::warn!(
        "Cookie decrypt: Windows os_crypt_key decoded to {} bytes, expected {}",
        decoded.len(),
        WINDOWS_KEY_LEN
      );
      return None;
    }

    log::info!(
      "Cookie decrypt: Windows os_crypt_key decoded successfully ({} bytes)",
      decoded.len()
    );
    Some(decoded)
  }

  #[cfg(target_os = "windows")]
  pub fn get_encryption_key(profile_data_path: &Path) -> Option<Vec<u8>> {
    match read_windows_local_state_key(profile_data_path) {
      Some(key) => {
        log::info!(
          "Cookie decrypt: using Windows Local State key ({} bytes)",
          key.len()
        );
        Some(key)
      }
      None => {
        if let Some(key) = read_windows_os_crypt_key(profile_data_path) {
          log::info!(
            "Cookie decrypt: using Windows os_crypt_key fallback ({} bytes)",
            key.len()
          );
          return Some(key);
        }

        log::warn!(
          "Cookie decrypt: no Windows encryption key available at {} or {}",
          profile_data_path.join("Local State").display(),
          profile_data_path.join("os_crypt_key").display()
        );
        None
      }
    }
  }

  #[cfg(target_os = "windows")]
  fn has_version_prefix(encrypted: &[u8]) -> bool {
    encrypted.starts_with(b"v10") || encrypted.starts_with(b"v11")
  }

  /// Decrypt a Chrome encrypted cookie value.
  ///
  /// Chromium prefixes encrypted values with `v10` / `v11` and stores the
  /// `SHA-256(host_key)` integrity prefix inside the plaintext before
  /// encrypting it. After decryption we verify and strip those 32 bytes when
  /// present. Passing `host_key` is required to do that verification.
  pub fn decrypt_with_optional_key(
    encrypted: &[u8],
    host_key: &str,
    key: Option<&[u8]>,
  ) -> Option<String> {
    if encrypted.len() < 3 {
      return None;
    }
    #[cfg(target_os = "windows")]
    {
      log::debug!(
        "Cookie decrypt: Windows attempt host={} encrypted={} key={}",
        host_key,
        encrypted.len(),
        key.map(|key| key.len()).unwrap_or(0)
      );

      let decrypted = if has_version_prefix(encrypted) {
        let key = match key {
          Some(key) if key.len() == WINDOWS_KEY_LEN => key,
          Some(key) => {
            log::warn!(
              "Cookie decrypt: unsupported Windows key length {} for host {}",
              key.len(),
              host_key
            );
            return None;
          }
          None => {
            log::warn!(
              "Cookie decrypt: missing Windows AES-GCM key for host {}",
              host_key
            );
            return None;
          }
        };
        if encrypted.len() < 3 + 12 {
          log::warn!(
            "Cookie decrypt: encrypted cookie too short for AES-GCM nonce host={} len={}",
            host_key,
            encrypted.len()
          );
          return None;
        }
        let key = Aes256Gcm::new_from_slice(key).ok()?;
        let nonce = Nonce::from_slice(&encrypted[3..15]);
        key.decrypt(nonce, &encrypted[15..]).ok()?
      } else {
        log::debug!(
          "Cookie decrypt: falling back to direct DPAPI blob for host {}",
          host_key
        );
        decrypt_dpapi_blob(encrypted)?
      };

      let result = strip_integrity_prefix(&decrypted, host_key);
      if result.is_none() {
        log::warn!(
          "Cookie decrypt: integrity strip failed host={} decrypted={}",
          host_key,
          decrypted.len()
        );
      }
      result
    }

    #[cfg(not(target_os = "windows"))]
    {
      log::debug!(
        "Cookie decrypt: legacy attempt host={} encrypted={} key={}",
        host_key,
        encrypted.len(),
        key.map(|key| key.len()).unwrap_or(0)
      );
      decrypt_legacy_cookie(encrypted, host_key, key?)
    }
  }

  pub fn decrypt(encrypted: &[u8], host_key: &str, key: &[u8]) -> Option<String> {
    decrypt_with_optional_key(encrypted, host_key, Some(key))
  }
}

/// Unified cookie representation that works across both browser types
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnifiedCookie {
  pub name: String,
  pub value: String,
  pub domain: String,
  pub path: String,
  pub expires: i64,
  pub is_secure: bool,
  pub is_http_only: bool,
  pub same_site: i32,
  pub creation_time: i64,
  pub last_accessed: i64,
}

/// Cookies grouped by domain for UI display
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomainCookies {
  pub domain: String,
  pub cookies: Vec<UnifiedCookie>,
  pub cookie_count: usize,
}

/// Result of reading cookies from a profile
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CookieReadResult {
  pub profile_id: String,
  pub browser_type: String,
  pub domains: Vec<DomainCookies>,
  pub total_count: usize,
}

/// Lightweight cookie metadata for the profile-info dialog. Computed without
/// decrypting any cookie values, so it stays cheap even for multi-MB Chromium
/// cookie stores and never blocks the runtime for noticeable time.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CookieStats {
  pub profile_id: String,
  pub browser_type: String,
  pub total_count: usize,
  /// Every domain the profile has cookies for, sorted by cookie count desc.
  pub domains: Vec<DomainCount>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomainCount {
  pub domain: String,
  pub count: usize,
}

/// Request to copy specific cookies
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CookieCopyRequest {
  pub source_profile_id: String,
  pub target_profile_ids: Vec<String>,
  pub selected_cookies: Vec<SelectedCookie>,
}

/// Identifies a specific cookie to copy
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectedCookie {
  pub domain: String,
  pub name: String,
}

/// Result of a copy operation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CookieCopyResult {
  pub target_profile_id: String,
  pub cookies_copied: usize,
  pub cookies_replaced: usize,
  pub errors: Vec<String>,
}

/// Result of a cookie import operation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CookieImportResult {
  pub cookies_imported: usize,
  pub cookies_replaced: usize,
  pub errors: Vec<String>,
}

pub struct CookieManager;

#[derive(Debug, Default)]
struct ChromeCookieReadStats {
  encrypted_rows: usize,
  decrypted_rows: usize,
  failed_decryptions: usize,
}

#[derive(Debug)]
struct ChromeCookieReadOutcome {
  cookies: Vec<UnifiedCookie>,
  stats: ChromeCookieReadStats,
}

impl CookieManager {
  /// Windows epoch offset: seconds between 1601-01-01 and 1970-01-01
  const WINDOWS_EPOCH_DIFF: i64 = 11644473600;

  fn get_chrome_encryption_key(profile: &BrowserProfile, profiles_dir: &Path) -> Option<Vec<u8>> {
    let profile_data_path = profile.get_profile_data_path(profiles_dir);
    chrome_decrypt::get_encryption_key(&profile_data_path)
  }

  fn wayfern_cookie_path(profile_data_path: &Path) -> PathBuf {
    let default_dir = profile_data_path.join("Default");
    #[cfg(target_os = "windows")]
    {
      default_dir.join("Network").join("Cookies")
    }
    #[cfg(not(target_os = "windows"))]
    {
      default_dir.join("Cookies")
    }
  }

  fn wayfern_cookie_path_candidates(profile_data_path: &Path) -> Vec<PathBuf> {
    let default_dir = profile_data_path.join("Default");
    let network_path = default_dir.join("Network").join("Cookies");
    let legacy_path = default_dir.join("Cookies");

    #[cfg(target_os = "windows")]
    {
      vec![network_path, legacy_path]
    }
    #[cfg(not(target_os = "windows"))]
    {
      vec![legacy_path, network_path]
    }
  }

  /// Get the cookie database path for a profile (read-side: errors if missing).
  fn get_cookie_db_path(profile: &BrowserProfile, profiles_dir: &Path) -> Result<PathBuf, String> {
    let profile_data_path = profile.get_profile_data_path(profiles_dir);

    match profile.browser.as_str() {
      "wayfern" => {
        let candidates = Self::wayfern_cookie_path_candidates(&profile_data_path);
        for path in &candidates {
          if path.exists() {
            return Ok(path.clone());
          }
        }

        let searched = candidates
          .iter()
          .map(|path| path.display().to_string())
          .collect::<Vec<_>>()
          .join(", ");
        Err(format!("Cookie database not found at any of: {searched}"))
      }
      "camoufox" => {
        let path = profile_data_path.join("cookies.sqlite");
        if path.exists() {
          Ok(path)
        } else {
          Err(format!("Cookie database not found at: {}", path.display()))
        }
      }
      _ => Err(format!(
        "Unsupported browser type for cookie operations: {}",
        profile.browser
      )),
    }
  }

  /// Get the cookie database path for a profile, creating an empty
  /// browser-compatible database if it doesn't exist yet. Use this for write
  /// paths (copy / import) so we can populate the cookie store of a profile
  /// that has never been launched.
  fn ensure_cookie_db_path(
    profile: &BrowserProfile,
    profiles_dir: &Path,
  ) -> Result<PathBuf, String> {
    let profile_data_path = profile.get_profile_data_path(profiles_dir);

    match profile.browser.as_str() {
      "wayfern" => {
        let path = Self::wayfern_cookie_path(&profile_data_path);
        if !path.exists() {
          Self::create_empty_chrome_cookies_db(&path)?;
        }
        Ok(path)
      }
      "camoufox" => {
        let path = profile_data_path.join("cookies.sqlite");
        if !path.exists() {
          Self::create_empty_firefox_cookies_db(&path)?;
        }
        Ok(path)
      }
      _ => Err(format!(
        "Unsupported browser type for cookie operations: {}",
        profile.browser
      )),
    }
  }

  /// Create an empty Chromium-format Cookies SQLite database at `path`.
  ///
  /// Schema matches what recent Chromium versions write on first launch:
  /// the `cookies` table, the `meta` table with version info, and the
  /// `host_key/top_frame_site_key/name/path` unique index. Chromium's cookie
  /// store migration code will upgrade this forward when Wayfern first
  /// launches the profile.
  fn create_empty_chrome_cookies_db(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
      std::fs::create_dir_all(parent)
        .map_err(|e| format!("Failed to create cookie directory: {e}"))?;
    }
    let conn =
      Connection::open(path).map_err(|e| format!("Failed to create cookie database: {e}"))?;
    conn
      .execute_batch(
        "CREATE TABLE cookies(
          creation_utc INTEGER NOT NULL,
          host_key TEXT NOT NULL,
          top_frame_site_key TEXT NOT NULL,
          name TEXT NOT NULL,
          value TEXT NOT NULL,
          encrypted_value BLOB NOT NULL DEFAULT '',
          path TEXT NOT NULL,
          expires_utc INTEGER NOT NULL,
          is_secure INTEGER NOT NULL,
          is_httponly INTEGER NOT NULL,
          last_access_utc INTEGER NOT NULL,
          has_expires INTEGER NOT NULL DEFAULT 1,
          is_persistent INTEGER NOT NULL DEFAULT 1,
          priority INTEGER NOT NULL DEFAULT 1,
          samesite INTEGER NOT NULL DEFAULT -1,
          source_scheme INTEGER NOT NULL DEFAULT 0,
          source_port INTEGER NOT NULL DEFAULT -1,
          last_update_utc INTEGER NOT NULL DEFAULT 0,
          source_type INTEGER NOT NULL DEFAULT 0,
          has_cross_site_ancestor INTEGER NOT NULL DEFAULT 0
        );
        CREATE UNIQUE INDEX cookies_unique_index
          ON cookies(host_key, top_frame_site_key, name, path);
        CREATE TABLE meta(
          key LONGVARCHAR NOT NULL UNIQUE PRIMARY KEY,
          value LONGVARCHAR
        );
        INSERT INTO meta VALUES('version', '23');
        INSERT INTO meta VALUES('last_compatible_version', '23');",
      )
      .map_err(|e| format!("Failed to initialize cookie database schema: {e}"))?;
    Ok(())
  }

  /// Create an empty Firefox-format cookies.sqlite database at `path`.
  fn create_empty_firefox_cookies_db(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
      std::fs::create_dir_all(parent)
        .map_err(|e| format!("Failed to create cookie directory: {e}"))?;
    }
    let conn =
      Connection::open(path).map_err(|e| format!("Failed to create cookie database: {e}"))?;
    conn
      .execute_batch(
        "CREATE TABLE moz_cookies (
          id INTEGER PRIMARY KEY,
          originAttributes TEXT NOT NULL DEFAULT '',
          name TEXT,
          value TEXT,
          host TEXT,
          path TEXT,
          expiry INTEGER,
          lastAccessed INTEGER,
          creationTime INTEGER,
          isSecure INTEGER,
          isHttpOnly INTEGER,
          inBrowserElement INTEGER DEFAULT 0,
          sameSite INTEGER DEFAULT 0,
          rawSameSite INTEGER DEFAULT 0,
          schemeMap INTEGER DEFAULT 0,
          CONSTRAINT moz_uniqueid UNIQUE (name, host, path, originAttributes)
        );",
      )
      .map_err(|e| format!("Failed to initialize cookie database schema: {e}"))?;
    Ok(())
  }

  /// Convert Chrome timestamp (Windows epoch, microseconds) to Unix timestamp (seconds)
  fn chrome_time_to_unix(chrome_time: i64) -> i64 {
    if chrome_time == 0 {
      return 0;
    }
    (chrome_time / 1_000_000) - Self::WINDOWS_EPOCH_DIFF
  }

  /// Convert Unix timestamp (seconds) to Chrome timestamp (Windows epoch, microseconds)
  fn unix_to_chrome_time(unix_time: i64) -> i64 {
    if unix_time == 0 {
      return 0;
    }
    (unix_time + Self::WINDOWS_EPOCH_DIFF) * 1_000_000
  }

  /// Read cookies from a Firefox/Camoufox profile
  fn read_firefox_cookies(db_path: &Path) -> Result<Vec<UnifiedCookie>, String> {
    let conn = Connection::open(db_path).map_err(|e| format!("Failed to open database: {e}"))?;

    let mut stmt = conn
      .prepare(
        "SELECT name, value, host, path, expiry, isSecure, isHttpOnly,
                        sameSite, creationTime, lastAccessed
                 FROM moz_cookies",
      )
      .map_err(|e| format!("Failed to prepare statement: {e}"))?;

    let cookies = stmt
      .query_map([], |row| {
        Ok(UnifiedCookie {
          name: row.get(0)?,
          value: row.get(1)?,
          domain: row.get(2)?,
          path: row.get(3)?,
          expires: row.get(4)?,
          is_secure: row.get::<_, i32>(5)? != 0,
          is_http_only: row.get::<_, i32>(6)? != 0,
          same_site: row.get(7)?,
          creation_time: row.get::<_, i64>(8)? / 1_000_000,
          last_accessed: row.get::<_, i64>(9)? / 1_000_000,
        })
      })
      .map_err(|e| format!("Failed to query cookies: {e}"))?
      .collect::<Result<Vec<_>, _>>()
      .map_err(|e| format!("Failed to collect cookies: {e}"))?;

    Ok(cookies)
  }

  /// Read cookies from a Chrome/Wayfern profile.
  /// Handles encrypted cookies by decrypting encrypted_value using the profile's encryption key.
  fn read_chrome_cookies(
    profile_id: &str,
    db_path: &Path,
    encryption_key: Option<&[u8]>,
  ) -> Result<Vec<UnifiedCookie>, String> {
    Self::read_chrome_cookies_with_stats(profile_id, db_path, encryption_key)
      .map(|outcome| outcome.cookies)
  }

  fn read_chrome_cookies_with_stats(
    profile_id: &str,
    db_path: &Path,
    encryption_key: Option<&[u8]>,
  ) -> Result<ChromeCookieReadOutcome, String> {
    log::info!(
      "Cookie export: reading Wayfern cookies for profile {} from {}",
      profile_id,
      db_path.display()
    );
    match encryption_key {
      Some(key) => log::info!(
        "Cookie export: encryption key available for profile {} ({} bytes)",
        profile_id,
        key.len()
      ),
      None => log::warn!(
        "Cookie export: no encryption key available for profile {}",
        profile_id
      ),
    }

    let conn = Connection::open(db_path).map_err(|e| format!("Failed to open database: {e}"))?;

    let total_rows: i64 = conn
      .query_row("SELECT COUNT(*) FROM cookies", [], |row| row.get(0))
      .unwrap_or(0);
    let encrypted_rows: i64 = conn
      .query_row(
        "SELECT COUNT(*) FROM cookies WHERE length(encrypted_value) > 0",
        [],
        |row| row.get(0),
      )
      .unwrap_or(0);
    let plaintext_rows: i64 = conn
      .query_row(
        "SELECT COUNT(*) FROM cookies WHERE length(value) > 0",
        [],
        |row| row.get(0),
      )
      .unwrap_or(0);
    log::info!(
      "Cookie export: DB stats for profile {} total={} plaintext={} encrypted={}",
      profile_id,
      total_rows,
      plaintext_rows,
      encrypted_rows
    );

    let mut stmt = conn
      .prepare(
        "SELECT name, value, host_key, path, expires_utc, is_secure,
                is_httponly, samesite, creation_utc, last_access_utc, encrypted_value
         FROM cookies",
      )
      .map_err(|e| format!("Failed to prepare statement: {e}"))?;

    let mut rows = stmt
      .query([])
      .map_err(|e| format!("Failed to query cookies: {e}"))?;
    let mut cookies = Vec::new();
    let mut stats = ChromeCookieReadStats::default();

    while let Some(row) = rows
      .next()
      .map_err(|e| format!("Failed to read cookie row: {e}"))?
    {
      let name: String = row
        .get(0)
        .map_err(|e| format!("Failed to read cookie name: {e}"))?;
      let plaintext_value: String = row
        .get(1)
        .map_err(|e| format!("Failed to read cookie value: {e}"))?;
      let domain: String = row
        .get(2)
        .map_err(|e| format!("Failed to read cookie domain: {e}"))?;
      let path: String = row
        .get(3)
        .map_err(|e| format!("Failed to read cookie path: {e}"))?;
      let expires_utc: i64 = row
        .get(4)
        .map_err(|e| format!("Failed to read cookie expiry: {e}"))?;
      let is_secure: i32 = row
        .get(5)
        .map_err(|e| format!("Failed to read cookie secure flag: {e}"))?;
      let is_httponly: i32 = row
        .get(6)
        .map_err(|e| format!("Failed to read cookie httpOnly flag: {e}"))?;
      let samesite: i32 = row
        .get(7)
        .map_err(|e| format!("Failed to read cookie sameSite: {e}"))?;
      let creation_utc: i64 = row
        .get(8)
        .map_err(|e| format!("Failed to read cookie creation time: {e}"))?;
      let last_access_utc: i64 = row
        .get(9)
        .map_err(|e| format!("Failed to read cookie last access time: {e}"))?;
      let encrypted_value: Vec<u8> = row
        .get(10)
        .map_err(|e| format!("Failed to read encrypted cookie value: {e}"))?;

      // Use plaintext value if available, otherwise decrypt encrypted_value.
      // Decryption needs the host_key (domain) to verify and strip the
      // SHA-256 integrity prefix Chromium prepends before encryption.
      let value = if !plaintext_value.is_empty() {
        log::debug!(
          "Cookie export: using plaintext value name={} host={} len={}",
          name,
          domain,
          plaintext_value.len()
        );
        plaintext_value
      } else if !encrypted_value.is_empty() {
        stats.encrypted_rows += 1;
        match chrome_decrypt::decrypt_with_optional_key(&encrypted_value, &domain, encryption_key) {
          Some(value) => {
            stats.decrypted_rows += 1;
            log::debug!(
              "Cookie export: decrypted cookie name={} host={} encrypted={} value_len={}",
              name,
              domain,
              encrypted_value.len(),
              value.len()
            );
            value
          }
          None => {
            stats.failed_decryptions += 1;
            if encryption_key.is_some() {
              log::warn!(
                "Cookie export: decryption failed name={} host={} encrypted={} bytes",
                name,
                domain,
                encrypted_value.len()
              );
            } else {
              log::warn!(
                "Cookie export: missing or unusable encryption key for encrypted cookie name={} host={} bytes={}",
                name,
                domain,
                encrypted_value.len()
              );
            }
            String::new()
          }
        }
      } else {
        log::debug!(
          "Cookie export: empty cookie value name={} host={}",
          name,
          domain
        );
        String::new()
      };

      cookies.push(UnifiedCookie {
        name,
        value,
        domain,
        path,
        expires: Self::chrome_time_to_unix(expires_utc),
        is_secure: is_secure != 0,
        is_http_only: is_httponly != 0,
        same_site: samesite,
        creation_time: Self::chrome_time_to_unix(creation_utc),
        last_accessed: Self::chrome_time_to_unix(last_access_utc),
      });
    }

    Ok(ChromeCookieReadOutcome { cookies, stats })
  }

  /// Write cookies to a Firefox/Camoufox profile.
  ///
  /// Firefox's `moz_cookies.expiry` is "seconds since Unix epoch", so `expiry = 0`
  /// is interpreted as 1970-01-01 and purged on read. To let imported session
  /// cookies survive browser restart, we rewrite them to a far-future expiry.
  ///
  /// `schemeMap` is a bitfield (1 = HTTP, 2 = HTTPS, 3 = both). Setting it based
  /// on `is_secure` preserves Firefox's scheme-bound cookie enforcement.
  fn write_firefox_cookies(
    db_path: &Path,
    cookies: &[UnifiedCookie],
  ) -> Result<(usize, usize), String> {
    let conn = Connection::open(db_path).map_err(|e| format!("Failed to open database: {e}"))?;

    let mut copied = 0;
    let mut replaced = 0;

    let now = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .unwrap()
      .as_secs() as i64;
    // Session cookies get 30 days of persistence so they survive restart.
    let session_cookie_expiry = now + 30 * 86400;

    for cookie in cookies {
      let expiry = if cookie.expires > 0 {
        cookie.expires
      } else {
        session_cookie_expiry
      };
      // schemeMap bitfield: 1 = HTTP, 2 = HTTPS
      let scheme_map: i32 = if cookie.is_secure { 2 } else { 1 };

      let existing: Option<i64> = conn
        .query_row(
          "SELECT id FROM moz_cookies WHERE host = ?1 AND name = ?2 AND path = ?3",
          params![&cookie.domain, &cookie.name, &cookie.path],
          |row| row.get(0),
        )
        .ok();

      if existing.is_some() {
        conn
          .execute(
            "UPDATE moz_cookies SET value = ?1, expiry = ?2, isSecure = ?3,
                     isHttpOnly = ?4, sameSite = ?5, rawSameSite = ?5,
                     lastAccessed = ?6, schemeMap = ?7
                     WHERE host = ?8 AND name = ?9 AND path = ?10",
            params![
              &cookie.value,
              expiry,
              cookie.is_secure as i32,
              cookie.is_http_only as i32,
              cookie.same_site,
              cookie.last_accessed * 1_000_000,
              scheme_map,
              &cookie.domain,
              &cookie.name,
              &cookie.path,
            ],
          )
          .map_err(|e| format!("Failed to update cookie: {e}"))?;
        replaced += 1;
      } else {
        conn
          .execute(
            "INSERT INTO moz_cookies
                     (originAttributes, name, value, host, path, expiry, lastAccessed,
                      creationTime, isSecure, isHttpOnly, sameSite, rawSameSite, schemeMap)
                     VALUES ('', ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10, ?11)",
            params![
              &cookie.name,
              &cookie.value,
              &cookie.domain,
              &cookie.path,
              expiry,
              cookie.last_accessed * 1_000_000,
              cookie.creation_time * 1_000_000,
              cookie.is_secure as i32,
              cookie.is_http_only as i32,
              cookie.same_site,
              scheme_map,
            ],
          )
          .map_err(|e| format!("Failed to insert cookie: {e}"))?;
        copied += 1;
      }
    }

    Ok((copied, replaced))
  }

  /// Write cookies to a Chrome/Wayfern profile.
  ///
  /// Always writes values as plaintext in the `value` column with an empty
  /// `encrypted_value`. Chromium reads plaintext on a per-row basis when
  /// `encrypted_value` is empty, so this mixes cleanly with any pre-existing
  /// encrypted cookies in the database. We avoid encrypting on write because
  /// the os_crypt key derivation between Wayfern's runtime and an external
  /// writer is not guaranteed to match, and a ciphertext Chromium can't
  /// decrypt silently produces an empty cookie value at runtime.
  fn write_chrome_cookies(
    db_path: &Path,
    cookies: &[UnifiedCookie],
  ) -> Result<(usize, usize), String> {
    let conn = Connection::open(db_path).map_err(|e| format!("Failed to open database: {e}"))?;

    let mut copied = 0;
    let mut replaced = 0;

    let now = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .unwrap()
      .as_secs() as i64;

    for cookie in cookies {
      // Session cookies (no expiry) must have has_expires/is_persistent = 0.
      // Otherwise Chromium interprets expires_utc=0 as 1601-01-01 (expired).
      let has_expires = if cookie.expires > 0 { 1 } else { 0 };
      let is_persistent = has_expires;
      // HTTPS cookies use 443, HTTP uses 80. source_port participates in
      // Chromium's scheme-bound cookie enforcement.
      let source_port: i32 = if cookie.is_secure { 443 } else { 80 };
      let source_scheme: i32 = if cookie.is_secure { 2 } else { 1 };

      let existing: Option<i64> = conn
        .query_row(
          "SELECT rowid FROM cookies WHERE host_key = ?1 AND name = ?2 AND path = ?3",
          params![&cookie.domain, &cookie.name, &cookie.path],
          |row| row.get(0),
        )
        .ok();

      if existing.is_some() {
        conn
          .execute(
            "UPDATE cookies SET value = ?1, encrypted_value = x'', expires_utc = ?2, is_secure = ?3,
                     is_httponly = ?4, samesite = ?5, last_access_utc = ?6, last_update_utc = ?7,
                     has_expires = ?8, is_persistent = ?9, source_scheme = ?10, source_port = ?11
                     WHERE host_key = ?12 AND name = ?13 AND path = ?14",
            params![
              &cookie.value,
              Self::unix_to_chrome_time(cookie.expires),
              cookie.is_secure as i32,
              cookie.is_http_only as i32,
              cookie.same_site,
              Self::unix_to_chrome_time(cookie.last_accessed),
              Self::unix_to_chrome_time(now),
              has_expires,
              is_persistent,
              source_scheme,
              source_port,
              &cookie.domain,
              &cookie.name,
              &cookie.path,
            ],
          )
          .map_err(|e| format!("Failed to update cookie: {e}"))?;
        replaced += 1;
      } else {
        conn
          .execute(
            "INSERT INTO cookies
                     (creation_utc, host_key, top_frame_site_key, name, value, encrypted_value,
                      path, expires_utc, is_secure, is_httponly, last_access_utc, has_expires,
                      is_persistent, priority, samesite, source_scheme, source_port, source_type,
                      has_cross_site_ancestor, last_update_utc)
                     VALUES (?1, ?2, '', ?3, ?4, x'', ?5, ?6, ?7, ?8, ?9, ?10, ?11, 1, ?12, ?13, ?14, 0, 0, ?15)",
            params![
              Self::unix_to_chrome_time(cookie.creation_time),
              &cookie.domain,
              &cookie.name,
              &cookie.value,
              &cookie.path,
              Self::unix_to_chrome_time(cookie.expires),
              cookie.is_secure as i32,
              cookie.is_http_only as i32,
              Self::unix_to_chrome_time(cookie.last_accessed),
              has_expires,
              is_persistent,
              cookie.same_site,
              source_scheme,
              source_port,
              Self::unix_to_chrome_time(now),
            ],
          )
          .map_err(|e| format!("Failed to insert cookie: {e}"))?;
        copied += 1;
      }
    }

    Ok((copied, replaced))
  }

  /// Public API: Read cookies from a profile
  pub fn read_cookies(profile_id: &str) -> Result<CookieReadResult, String> {
    let profile_manager = ProfileManager::instance();
    let profiles_dir = profile_manager.get_profiles_dir();
    let profiles = profile_manager
      .list_profiles()
      .map_err(|e| format!("Failed to list profiles: {e}"))?;

    let profile = profiles
      .iter()
      .find(|p| p.id.to_string() == profile_id)
      .ok_or_else(|| format!("Profile not found: {profile_id}"))?;

    let db_path = Self::get_cookie_db_path(profile, &profiles_dir)?;
    log::info!(
      "Cookie export: profile {} ({}) db path {}",
      profile_id,
      profile.browser,
      db_path.display()
    );

    let cookies = match profile.browser.as_str() {
      "camoufox" => Self::read_firefox_cookies(&db_path)?,
      "wayfern" => {
        let key = Self::get_chrome_encryption_key(profile, &profiles_dir);
        Self::read_chrome_cookies(profile_id, &db_path, key.as_deref())?
      }
      _ => return Err(format!("Unsupported browser type: {}", profile.browser)),
    };

    let mut domain_map: HashMap<String, Vec<UnifiedCookie>> = HashMap::new();

    for cookie in cookies {
      domain_map
        .entry(cookie.domain.clone())
        .or_default()
        .push(cookie);
    }

    let mut domains: Vec<DomainCookies> = domain_map
      .into_iter()
      .map(|(domain, cookies)| DomainCookies {
        domain,
        cookie_count: cookies.len(),
        cookies,
      })
      .collect();

    domains.sort_by(|a, b| a.domain.cmp(&b.domain));

    let total_count = domains.iter().map(|d| d.cookie_count).sum();
    log::info!(
      "Cookie export: profile {} read complete domains={} cookies={}",
      profile_id,
      domains.len(),
      total_count
    );

    Ok(CookieReadResult {
      profile_id: profile_id.to_string(),
      browser_type: profile.browser.clone(),
      domains,
      total_count,
    })
  }

  /// Open the cookie SQLite database read-only without acquiring any lock.
  ///
  /// `immutable=1` tells SQLite the file will not change during the read,
  /// which causes it to skip all locking. That lets us read metadata even
  /// while the browser holds an exclusive lock on the cookies database —
  /// the trade-off is that we may see a slightly stale snapshot, which is
  /// acceptable for the badge/preview use cases this powers.
  fn open_cookie_db_readonly(db_path: &Path) -> Result<Connection, String> {
    let path_str = db_path.to_string_lossy();
    if path_str.contains('?') || path_str.contains('#') {
      return Err(
        serde_json::json!({
          "code": "COOKIE_DB_UNAVAILABLE",
          "params": { "detail": "profile path contains a reserved URI character" }
        })
        .to_string(),
      );
    }
    let uri = format!("file:{path_str}?mode=ro&immutable=1");
    Connection::open_with_flags(
      &uri,
      OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| {
      let code = if e.to_string().to_lowercase().contains("locked") {
        "COOKIE_DB_LOCKED"
      } else {
        "COOKIE_DB_UNAVAILABLE"
      };
      serde_json::json!({
        "code": code,
        "params": { "detail": e.to_string() }
      })
      .to_string()
    })
  }

  /// Public API: read lightweight stats (total count + top 5 domains) for a
  /// profile's cookie store. Reads from a snapshot view of the SQLite file
  /// without holding a lock, so this works while the browser is running.
  pub fn read_stats(profile_id: &str) -> Result<CookieStats, String> {
    let profile_manager = ProfileManager::instance();
    let profiles_dir = profile_manager.get_profiles_dir();
    let profiles = profile_manager.list_profiles().map_err(|e| {
      serde_json::json!({
        "code": "COOKIE_DB_UNAVAILABLE",
        "params": { "detail": e.to_string() }
      })
      .to_string()
    })?;

    let profile = profiles
      .iter()
      .find(|p| p.id.to_string() == profile_id)
      .ok_or_else(|| serde_json::json!({ "code": "PROFILE_NOT_FOUND" }).to_string())?;

    let db_path = Self::get_cookie_db_path(profile, &profiles_dir).map_err(|e| {
      serde_json::json!({
        "code": "COOKIE_DB_UNAVAILABLE",
        "params": { "detail": e }
      })
      .to_string()
    })?;

    let conn = Self::open_cookie_db_readonly(&db_path)?;

    let (count_sql, domain_sql) = match profile.browser.as_str() {
      "camoufox" => (
        "SELECT COUNT(*) FROM moz_cookies",
        "SELECT host, COUNT(*) FROM moz_cookies GROUP BY host ORDER BY COUNT(*) DESC, host ASC",
      ),
      "wayfern" => (
        "SELECT COUNT(*) FROM cookies",
        "SELECT host_key, COUNT(*) FROM cookies GROUP BY host_key ORDER BY COUNT(*) DESC, host_key ASC",
      ),
      _ => {
        return Err(
          serde_json::json!({
            "code": "COOKIE_DB_UNAVAILABLE",
            "params": { "detail": format!("unsupported browser: {}", profile.browser) }
          })
          .to_string(),
        )
      }
    };

    let total_count: usize = conn
      .query_row(count_sql, [], |row| row.get::<_, i64>(0))
      .map_err(|e| {
        serde_json::json!({
          "code": "COOKIE_DB_UNAVAILABLE",
          "params": { "detail": e.to_string() }
        })
        .to_string()
      })? as usize;

    let mut stmt = conn.prepare(domain_sql).map_err(|e| {
      serde_json::json!({
        "code": "COOKIE_DB_UNAVAILABLE",
        "params": { "detail": e.to_string() }
      })
      .to_string()
    })?;
    let domains: Vec<DomainCount> = stmt
      .query_map([], |row| {
        Ok(DomainCount {
          domain: row.get::<_, String>(0)?,
          count: row.get::<_, i64>(1)? as usize,
        })
      })
      .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
      .map_err(|e| {
        serde_json::json!({
          "code": "COOKIE_DB_UNAVAILABLE",
          "params": { "detail": e.to_string() }
        })
        .to_string()
      })?;

    Ok(CookieStats {
      profile_id: profile_id.to_string(),
      browser_type: profile.browser.clone(),
      total_count,
      domains,
    })
  }

  /// Public API: Copy cookies between profiles
  pub async fn copy_cookies(
    app_handle: &AppHandle,
    request: CookieCopyRequest,
  ) -> Result<Vec<CookieCopyResult>, String> {
    let profile_manager = ProfileManager::instance();
    let profiles_dir = profile_manager.get_profiles_dir();
    let profiles = profile_manager
      .list_profiles()
      .map_err(|e| format!("Failed to list profiles: {e}"))?;

    let source = profiles
      .iter()
      .find(|p| p.id.to_string() == request.source_profile_id)
      .ok_or_else(|| format!("Source profile not found: {}", request.source_profile_id))?;

    let source_db_path = Self::get_cookie_db_path(source, &profiles_dir)?;
    let all_cookies = match source.browser.as_str() {
      "camoufox" => Self::read_firefox_cookies(&source_db_path)?,
      "wayfern" => {
        let key = Self::get_chrome_encryption_key(source, &profiles_dir);
        Self::read_chrome_cookies(&source.id.to_string(), &source_db_path, key.as_deref())?
      }
      _ => return Err(format!("Unsupported browser type: {}", source.browser)),
    };

    let cookies_to_copy: Vec<UnifiedCookie> = if request.selected_cookies.is_empty() {
      all_cookies
    } else {
      all_cookies
        .into_iter()
        .filter(|c| {
          request.selected_cookies.iter().any(|s| {
            if s.name.is_empty() {
              c.domain == s.domain
            } else {
              c.domain == s.domain && c.name == s.name
            }
          })
        })
        .collect()
    };

    let mut results = Vec::new();

    for target_id in &request.target_profile_ids {
      let target = match profiles.iter().find(|p| p.id.to_string() == *target_id) {
        Some(p) => p,
        None => {
          results.push(CookieCopyResult {
            target_profile_id: target_id.clone(),
            cookies_copied: 0,
            cookies_replaced: 0,
            errors: vec![format!("Profile not found: {target_id}")],
          });
          continue;
        }
      };

      let is_running = profile_manager
        .check_browser_status(app_handle.clone(), target)
        .await
        .unwrap_or(false);

      if is_running {
        results.push(CookieCopyResult {
          target_profile_id: target_id.clone(),
          cookies_copied: 0,
          cookies_replaced: 0,
          errors: vec![format!("Browser is running for profile: {}", target.name)],
        });
        continue;
      }

      // Target may be a brand-new profile that has never been launched, so
      // its Cookies DB file doesn't exist yet. Create an empty one on demand.
      let target_db_path = match Self::ensure_cookie_db_path(target, &profiles_dir) {
        Ok(p) => p,
        Err(e) => {
          results.push(CookieCopyResult {
            target_profile_id: target_id.clone(),
            cookies_copied: 0,
            cookies_replaced: 0,
            errors: vec![e],
          });
          continue;
        }
      };

      let write_result = match target.browser.as_str() {
        "camoufox" => Self::write_firefox_cookies(&target_db_path, &cookies_to_copy),
        "wayfern" => Self::write_chrome_cookies(&target_db_path, &cookies_to_copy),
        _ => {
          results.push(CookieCopyResult {
            target_profile_id: target_id.clone(),
            cookies_copied: 0,
            cookies_replaced: 0,
            errors: vec![format!("Unsupported browser: {}", target.browser)],
          });
          continue;
        }
      };

      match write_result {
        Ok((copied, replaced)) => {
          results.push(CookieCopyResult {
            target_profile_id: target_id.clone(),
            cookies_copied: copied,
            cookies_replaced: replaced,
            errors: vec![],
          });
        }
        Err(e) => {
          results.push(CookieCopyResult {
            target_profile_id: target_id.clone(),
            cookies_copied: 0,
            cookies_replaced: 0,
            errors: vec![e],
          });
        }
      }
    }

    Ok(results)
  }

  /// Parse Netscape format cookies from text content
  fn parse_netscape_cookies(content: &str) -> (Vec<UnifiedCookie>, Vec<String>) {
    let mut cookies = Vec::new();
    let mut errors = Vec::new();
    let now = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .unwrap()
      .as_secs() as i64;

    for (i, line) in content.lines().enumerate() {
      let line = line.trim();
      if line.is_empty() || line.starts_with('#') {
        continue;
      }

      let fields: Vec<&str> = line.split('\t').collect();
      if fields.len() < 7 {
        errors.push(format!(
          "Line {}: expected 7 tab-separated fields, got {}",
          i + 1,
          fields.len()
        ));
        continue;
      }

      let domain = fields[0].to_string();
      let path = fields[2].to_string();
      let is_secure = fields[3].eq_ignore_ascii_case("TRUE");
      let expires = fields[4].parse::<i64>().unwrap_or(0);
      let name = fields[5].to_string();
      let value = fields[6].to_string();

      cookies.push(UnifiedCookie {
        name,
        value,
        domain,
        path,
        expires,
        is_secure,
        is_http_only: false,
        same_site: 0,
        creation_time: now,
        last_accessed: now,
      });
    }

    (cookies, errors)
  }

  /// Parse JSON format cookies (array of cookie objects, e.g. from browser extensions)
  fn parse_json_cookies(content: &str) -> (Vec<UnifiedCookie>, Vec<String>) {
    let mut cookies = Vec::new();
    let mut errors = Vec::new();
    let now = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .unwrap()
      .as_secs() as i64;

    let arr: Vec<Value> = match serde_json::from_str(content) {
      Ok(v) => v,
      Err(e) => {
        errors.push(format!("Failed to parse JSON: {e}"));
        return (cookies, errors);
      }
    };

    for (i, obj) in arr.iter().enumerate() {
      let name = match obj.get("name").and_then(|v| v.as_str()) {
        Some(s) => s.to_string(),
        None => {
          errors.push(format!("Cookie {}: missing 'name' field", i + 1));
          continue;
        }
      };
      let value = obj
        .get("value")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
      let domain = match obj.get("domain").and_then(|v| v.as_str()) {
        Some(s) => s.to_string(),
        None => {
          errors.push(format!("Cookie {}: missing 'domain' field", i + 1));
          continue;
        }
      };
      let path = obj
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("/")
        .to_string();
      let is_secure = obj.get("secure").and_then(|v| v.as_bool()).unwrap_or(false);
      let is_http_only = obj
        .get("httpOnly")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
      let is_session = obj
        .get("session")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
      let expires = if is_session {
        0
      } else {
        obj
          .get("expirationDate")
          .and_then(|v| v.as_f64())
          .map(|f| f as i64)
          .unwrap_or(0)
      };
      let same_site = obj
        .get("sameSite")
        .and_then(|v| v.as_str())
        .map(|s| match s {
          "lax" => 1,
          "strict" => 2,
          _ => 0, // "no_restriction" or unrecognized
        })
        .unwrap_or(0);

      cookies.push(UnifiedCookie {
        name,
        value,
        domain,
        path,
        expires,
        is_secure,
        is_http_only,
        same_site,
        creation_time: now,
        last_accessed: now,
      });
    }

    (cookies, errors)
  }

  /// Auto-detect cookie format and parse
  fn parse_cookies(content: &str) -> (Vec<UnifiedCookie>, Vec<String>) {
    let trimmed = content.trim();
    if trimmed.starts_with('[') && serde_json::from_str::<Vec<Value>>(trimmed).is_ok() {
      return Self::parse_json_cookies(trimmed);
    }
    Self::parse_netscape_cookies(content)
  }

  /// Format cookies as Netscape TXT
  pub fn format_netscape_cookies(cookies: &[UnifiedCookie]) -> String {
    let mut lines = Vec::new();
    lines.push("# Netscape HTTP Cookie File".to_string());
    for cookie in cookies {
      let flag = if cookie.domain.starts_with('.') {
        "TRUE"
      } else {
        "FALSE"
      };
      let secure = if cookie.is_secure { "TRUE" } else { "FALSE" };
      lines.push(format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}",
        cookie.domain, flag, cookie.path, secure, cookie.expires, cookie.name, cookie.value
      ));
    }
    lines.join("\n")
  }

  /// Format cookies as JSON
  pub fn format_json_cookies(cookies: &[UnifiedCookie]) -> String {
    let arr: Vec<Value> = cookies
      .iter()
      .map(|c| {
        let same_site_str = match c.same_site {
          1 => "lax",
          2 => "strict",
          _ => "no_restriction",
        };
        serde_json::json!({
          "name": c.name,
          "value": c.value,
          "domain": c.domain,
          "path": c.path,
          "secure": c.is_secure,
          "httpOnly": c.is_http_only,
          "sameSite": same_site_str,
          "expirationDate": c.expires,
          "session": c.expires == 0,
          "hostOnly": !c.domain.starts_with('.'),
        })
      })
      .collect();
    serde_json::to_string_pretty(&arr).unwrap_or_else(|_| "[]".to_string())
  }

  /// Public API: Import cookies with auto-format detection
  pub async fn import_cookies(
    app_handle: &AppHandle,
    profile_id: &str,
    content: &str,
  ) -> Result<CookieImportResult, String> {
    let profile_manager = ProfileManager::instance();
    let profiles_dir = profile_manager.get_profiles_dir();
    let profiles = profile_manager
      .list_profiles()
      .map_err(|e| format!("Failed to list profiles: {e}"))?;

    let profile = profiles
      .iter()
      .find(|p| p.id.to_string() == profile_id)
      .ok_or_else(|| format!("Profile not found: {profile_id}"))?;

    let is_running = profile_manager
      .check_browser_status(app_handle.clone(), profile)
      .await
      .unwrap_or(false);

    if is_running {
      return Err(format!(
        "Cannot import cookies while browser is running for profile: {}",
        profile.name
      ));
    }

    let (cookies, parse_errors) = Self::parse_cookies(content);

    if cookies.is_empty() {
      return Err("No valid cookies found in the file".to_string());
    }

    // Profile may have never been launched yet — create an empty DB on demand.
    let db_path = Self::ensure_cookie_db_path(profile, &profiles_dir)?;

    let write_result = match profile.browser.as_str() {
      "camoufox" => Self::write_firefox_cookies(&db_path, &cookies),
      "wayfern" => Self::write_chrome_cookies(&db_path, &cookies),
      _ => return Err(format!("Unsupported browser type: {}", profile.browser)),
    };

    match write_result {
      Ok((imported, replaced)) => Ok(CookieImportResult {
        cookies_imported: imported,
        cookies_replaced: replaced,
        errors: parse_errors,
      }),
      Err(e) => Err(format!("Failed to write cookies: {e}")),
    }
  }

  /// Import cookies into a profile without checking whether the browser is
  /// currently running. This is intended for archive restores where the
  /// profile is created from scratch and the caller already controls the
  /// lifecycle.
  pub fn import_cookies_into_profile(
    profile: &BrowserProfile,
    profiles_dir: &Path,
    content: &str,
  ) -> Result<CookieImportResult, String> {
    let (cookies, parse_errors) = Self::parse_cookies(content);

    let db_path = Self::ensure_cookie_db_path(profile, profiles_dir)?;
    let conn = Connection::open(&db_path)
      .map_err(|e| format!("Failed to open cookie database for restore: {e}"))?;

    match profile.browser.as_str() {
      "camoufox" => {
        conn
          .execute("DELETE FROM moz_cookies", [])
          .map_err(|e| format!("Failed to clear existing cookies: {e}"))?;
      }
      "wayfern" => {
        conn
          .execute("DELETE FROM cookies", [])
          .map_err(|e| format!("Failed to clear existing cookies: {e}"))?;
      }
      _ => return Err(format!("Unsupported browser type: {}", profile.browser)),
    }
    drop(conn);

    if cookies.is_empty() {
      return Ok(CookieImportResult {
        cookies_imported: 0,
        cookies_replaced: 0,
        errors: parse_errors,
      });
    }

    let write_result = match profile.browser.as_str() {
      "camoufox" => Self::write_firefox_cookies(&db_path, &cookies),
      "wayfern" => Self::write_chrome_cookies(&db_path, &cookies),
      _ => unreachable!(),
    };

    match write_result {
      Ok((imported, replaced)) => Ok(CookieImportResult {
        cookies_imported: imported,
        cookies_replaced: replaced,
        errors: parse_errors,
      }),
      Err(e) => Err(format!("Failed to write cookies: {e}")),
    }
  }

  /// Export normalized cookies for profile archives. If Chromium decryption is
  /// incomplete, omit the normalized cookie archive so import keeps the raw
  /// profile cookie DB copied from the export instead of replacing it with
  /// empty plaintext values.
  pub fn export_cookies_for_archive(
    profile: &BrowserProfile,
    profiles_dir: &Path,
  ) -> Result<Option<String>, String> {
    let cookies = match profile.browser.as_str() {
      "camoufox" => Self::read_firefox_cookies(&Self::get_cookie_db_path(profile, profiles_dir)?)?,
      "wayfern" => {
        let db_path = Self::get_cookie_db_path(profile, profiles_dir)?;
        let key = Self::get_chrome_encryption_key(profile, profiles_dir);
        let outcome =
          Self::read_chrome_cookies_with_stats(&profile.id.to_string(), &db_path, key.as_deref())?;
        if outcome.stats.failed_decryptions > 0 {
          log::warn!(
            "Cookie export: skipping normalized cookies.json for profile {} because {}/{} encrypted cookies could not be decrypted",
            profile.id,
            outcome.stats.failed_decryptions,
            outcome.stats.encrypted_rows
          );
          return Ok(None);
        }
        outcome.cookies
      }
      _ => return Err(format!("Unsupported browser type: {}", profile.browser)),
    };

    Ok(Some(Self::format_json_cookies(&cookies)))
  }

  /// Public API: Export cookies from a profile in the specified format
  pub fn export_cookies(profile_id: &str, format: &str) -> Result<String, String> {
    let result = Self::read_cookies(profile_id)?;
    let all_cookies: Vec<UnifiedCookie> =
      result.domains.into_iter().flat_map(|d| d.cookies).collect();
    let empty_values = all_cookies
      .iter()
      .filter(|cookie| cookie.value.is_empty())
      .count();
    log::info!(
      "Cookie export: profile {} format={} total_cookies={} empty_values={}",
      profile_id,
      format,
      all_cookies.len(),
      empty_values
    );

    match format {
      "json" => {
        let output = Self::format_json_cookies(&all_cookies);
        log::info!(
          "Cookie export: JSON output size for profile {} is {} bytes",
          profile_id,
          output.len()
        );
        Ok(output)
      }
      "netscape" => {
        let output = Self::format_netscape_cookies(&all_cookies);
        log::info!(
          "Cookie export: Netscape output size for profile {} is {} bytes",
          profile_id,
          output.len()
        );
        Ok(output)
      }
      _ => Err(format!("Unsupported export format: {format}")),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_parse_netscape_cookies_valid() {
    let content = "# Netscape HTTP Cookie File\n\
      .example.com\tTRUE\t/\tTRUE\t1700000000\tsession_id\tabc123\n\
      example.com\tFALSE\t/path\tFALSE\t0\ttoken\txyz";
    let (cookies, errors) = CookieManager::parse_netscape_cookies(content);
    assert_eq!(cookies.len(), 2);
    assert!(errors.is_empty());

    assert_eq!(cookies[0].domain, ".example.com");
    assert_eq!(cookies[0].name, "session_id");
    assert_eq!(cookies[0].value, "abc123");
    assert_eq!(cookies[0].path, "/");
    assert!(cookies[0].is_secure);
    assert_eq!(cookies[0].expires, 1700000000);

    assert_eq!(cookies[1].domain, "example.com");
    assert!(!cookies[1].is_secure);
    assert_eq!(cookies[1].expires, 0);
  }

  #[test]
  fn test_parse_netscape_cookies_skips_comments_and_blanks() {
    let content = "# Comment line\n\n  \n# Another comment\n\
      .test.com\tTRUE\t/\tFALSE\t0\tname\tvalue\n";
    let (cookies, errors) = CookieManager::parse_netscape_cookies(content);
    assert_eq!(cookies.len(), 1);
    assert!(errors.is_empty());
  }

  #[test]
  fn test_parse_netscape_cookies_malformed_lines() {
    let content = "not\tenough\tfields\n\
      .ok.com\tTRUE\t/\tFALSE\t0\tname\tvalue\n";
    let (cookies, errors) = CookieManager::parse_netscape_cookies(content);
    assert_eq!(cookies.len(), 1);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("expected 7 tab-separated fields"));
  }

  #[test]
  fn test_parse_json_cookies_valid() {
    let content = r#"[
      {
        "name": "sid",
        "value": "abc",
        "domain": ".example.com",
        "path": "/",
        "secure": true,
        "httpOnly": true,
        "sameSite": "lax",
        "expirationDate": 1700000000,
        "session": false
      }
    ]"#;
    let (cookies, errors) = CookieManager::parse_json_cookies(content);
    assert_eq!(cookies.len(), 1);
    assert!(errors.is_empty());
    assert_eq!(cookies[0].name, "sid");
    assert_eq!(cookies[0].domain, ".example.com");
    assert!(cookies[0].is_secure);
    assert!(cookies[0].is_http_only);
    assert_eq!(cookies[0].same_site, 1);
    assert_eq!(cookies[0].expires, 1700000000);
  }

  #[test]
  fn test_parse_json_cookies_session() {
    let content = r#"[{"name": "s", "value": "v", "domain": ".d.com", "session": true, "expirationDate": 9999}]"#;
    let (cookies, errors) = CookieManager::parse_json_cookies(content);
    assert_eq!(cookies.len(), 1);
    assert!(errors.is_empty());
    assert_eq!(cookies[0].expires, 0);
  }

  #[test]
  fn test_parse_json_cookies_same_site_mapping() {
    let content = r#"[
      {"name": "a", "value": "", "domain": ".d.com", "sameSite": "no_restriction"},
      {"name": "b", "value": "", "domain": ".d.com", "sameSite": "lax"},
      {"name": "c", "value": "", "domain": ".d.com", "sameSite": "strict"}
    ]"#;
    let (cookies, _) = CookieManager::parse_json_cookies(content);
    assert_eq!(cookies[0].same_site, 0);
    assert_eq!(cookies[1].same_site, 1);
    assert_eq!(cookies[2].same_site, 2);
  }

  #[test]
  fn test_parse_cookies_auto_detect_json() {
    let content = r#"[{"name": "x", "value": "y", "domain": ".test.com"}]"#;
    let (cookies, _) = CookieManager::parse_cookies(content);
    assert_eq!(cookies.len(), 1);
    assert_eq!(cookies[0].name, "x");
  }

  #[test]
  fn test_parse_cookies_auto_detect_netscape() {
    let content = ".test.com\tTRUE\t/\tFALSE\t0\tname\tvalue";
    let (cookies, _) = CookieManager::parse_cookies(content);
    assert_eq!(cookies.len(), 1);
    assert_eq!(cookies[0].name, "name");
  }

  #[test]
  fn test_format_netscape_cookies() {
    let cookies = vec![UnifiedCookie {
      name: "sid".to_string(),
      value: "abc".to_string(),
      domain: ".example.com".to_string(),
      path: "/".to_string(),
      expires: 1700000000,
      is_secure: true,
      is_http_only: false,
      same_site: 0,
      creation_time: 0,
      last_accessed: 0,
    }];
    let output = CookieManager::format_netscape_cookies(&cookies);
    assert!(output.contains("# Netscape HTTP Cookie File"));
    assert!(output.contains(".example.com\tTRUE\t/\tTRUE\t1700000000\tsid\tabc"));
  }

  #[test]
  fn test_format_json_cookies() {
    let cookies = vec![UnifiedCookie {
      name: "sid".to_string(),
      value: "abc".to_string(),
      domain: ".example.com".to_string(),
      path: "/".to_string(),
      expires: 1700000000,
      is_secure: true,
      is_http_only: true,
      same_site: 1,
      creation_time: 0,
      last_accessed: 0,
    }];
    let output = CookieManager::format_json_cookies(&cookies);
    let parsed: Vec<Value> = serde_json::from_str(&output).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0]["name"], "sid");
    assert_eq!(parsed[0]["sameSite"], "lax");
    assert_eq!(parsed[0]["session"], false);
    assert_eq!(parsed[0]["hostOnly"], false);
  }

  #[test]
  fn test_netscape_roundtrip() {
    let cookies = vec![
      UnifiedCookie {
        name: "a".to_string(),
        value: "1".to_string(),
        domain: ".d.com".to_string(),
        path: "/".to_string(),
        expires: 1700000000,
        is_secure: true,
        is_http_only: false,
        same_site: 0,
        creation_time: 0,
        last_accessed: 0,
      },
      UnifiedCookie {
        name: "b".to_string(),
        value: "2".to_string(),
        domain: "d.com".to_string(),
        path: "/p".to_string(),
        expires: 0,
        is_secure: false,
        is_http_only: false,
        same_site: 0,
        creation_time: 0,
        last_accessed: 0,
      },
    ];
    let formatted = CookieManager::format_netscape_cookies(&cookies);
    let (parsed, errors) = CookieManager::parse_netscape_cookies(&formatted);
    assert!(errors.is_empty());
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].name, "a");
    assert_eq!(parsed[0].domain, ".d.com");
    assert!(parsed[0].is_secure);
    assert_eq!(parsed[1].name, "b");
    assert_eq!(parsed[1].domain, "d.com");
  }

  #[test]
  fn test_json_roundtrip() {
    let cookies = vec![UnifiedCookie {
      name: "tok".to_string(),
      value: "xyz".to_string(),
      domain: ".site.org".to_string(),
      path: "/app".to_string(),
      expires: 1700000000,
      is_secure: false,
      is_http_only: true,
      same_site: 2,
      creation_time: 0,
      last_accessed: 0,
    }];
    let formatted = CookieManager::format_json_cookies(&cookies);
    let (parsed, errors) = CookieManager::parse_json_cookies(&formatted);
    assert!(errors.is_empty());
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].name, "tok");
    assert_eq!(parsed[0].domain, ".site.org");
    assert_eq!(parsed[0].path, "/app");
    assert!(!parsed[0].is_secure);
    assert!(parsed[0].is_http_only);
    assert_eq!(parsed[0].same_site, 2);
    assert_eq!(parsed[0].expires, 1700000000);
  }

  #[test]
  fn test_chrome_time_to_unix() {
    assert_eq!(CookieManager::chrome_time_to_unix(0), 0);
    let chrome_time: i64 = (1700000000 + CookieManager::WINDOWS_EPOCH_DIFF) * 1_000_000;
    assert_eq!(CookieManager::chrome_time_to_unix(chrome_time), 1700000000);
  }

  #[test]
  fn test_unix_to_chrome_time() {
    assert_eq!(CookieManager::unix_to_chrome_time(0), 0);
    let expected = (1700000000 + CookieManager::WINDOWS_EPOCH_DIFF) * 1_000_000;
    assert_eq!(CookieManager::unix_to_chrome_time(1700000000), expected);
  }

  #[test]
  fn test_chrome_time_roundtrip() {
    let unix = 1700000000_i64;
    let chrome = CookieManager::unix_to_chrome_time(unix);
    assert_eq!(CookieManager::chrome_time_to_unix(chrome), unix);
  }

  /// Set up a minimal Chrome cookie SQLite schema for testing writes.
  fn create_chrome_cookies_db(path: &Path) {
    let conn = Connection::open(path).unwrap();
    conn
      .execute_batch(
        "CREATE TABLE cookies (
          creation_utc INTEGER NOT NULL,
          host_key TEXT NOT NULL,
          top_frame_site_key TEXT NOT NULL,
          name TEXT NOT NULL,
          value TEXT NOT NULL,
          encrypted_value BLOB NOT NULL DEFAULT '',
          path TEXT NOT NULL,
          expires_utc INTEGER NOT NULL,
          is_secure INTEGER NOT NULL,
          is_httponly INTEGER NOT NULL,
          last_access_utc INTEGER NOT NULL,
          has_expires INTEGER NOT NULL DEFAULT 1,
          is_persistent INTEGER NOT NULL DEFAULT 1,
          priority INTEGER NOT NULL DEFAULT 1,
          samesite INTEGER NOT NULL DEFAULT -1,
          source_scheme INTEGER NOT NULL DEFAULT 0,
          source_port INTEGER NOT NULL DEFAULT -1,
          last_update_utc INTEGER NOT NULL DEFAULT 0,
          source_type INTEGER NOT NULL DEFAULT 0,
          has_cross_site_ancestor INTEGER NOT NULL DEFAULT 0
        );",
      )
      .unwrap();
  }

  /// Set up a minimal Firefox moz_cookies SQLite schema for testing writes.
  fn create_firefox_cookies_db(path: &Path) {
    let conn = Connection::open(path).unwrap();
    conn
      .execute_batch(
        "CREATE TABLE moz_cookies (
          id INTEGER PRIMARY KEY,
          originAttributes TEXT NOT NULL DEFAULT '',
          name TEXT,
          value TEXT,
          host TEXT,
          path TEXT,
          expiry INTEGER,
          lastAccessed INTEGER,
          creationTime INTEGER,
          isSecure INTEGER,
          isHttpOnly INTEGER,
          inBrowserElement INTEGER DEFAULT 0,
          sameSite INTEGER DEFAULT 0,
          rawSameSite INTEGER DEFAULT 0,
          schemeMap INTEGER DEFAULT 0,
          CONSTRAINT moz_uniqueid UNIQUE (name, host, path, originAttributes)
        );",
      )
      .unwrap();
  }

  #[test]
  fn test_write_chrome_cookies_stores_plaintext_values() {
    let tmp = std::env::temp_dir().join(format!("dudu_cookie_test_{}.db", uuid::Uuid::new_v4()));
    create_chrome_cookies_db(&tmp);

    let cookies = vec![UnifiedCookie {
      name: "c_user".to_string(),
      value: "100012345".to_string(),
      domain: ".facebook.com".to_string(),
      path: "/".to_string(),
      expires: 1800000000,
      is_secure: true,
      is_http_only: true,
      same_site: 0,
      creation_time: 1700000000,
      last_accessed: 1700000000,
    }];

    let (inserted, replaced) = CookieManager::write_chrome_cookies(&tmp, &cookies).unwrap();
    assert_eq!(inserted, 1);
    assert_eq!(replaced, 0);

    let conn = Connection::open(&tmp).unwrap();
    let (value, encrypted, has_expires, is_persistent, source_scheme, source_port): (
      String,
      Vec<u8>,
      i32,
      i32,
      i32,
      i32,
    ) = conn
      .query_row(
        "SELECT value, encrypted_value, has_expires, is_persistent, source_scheme, source_port
         FROM cookies WHERE name = ?1",
        params!["c_user"],
        |row| {
          Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
            row.get(5)?,
          ))
        },
      )
      .unwrap();

    // Core fix: plaintext in value, empty encrypted_value
    assert_eq!(value, "100012345");
    assert!(encrypted.is_empty());
    // Persistent cookie since expires > 0
    assert_eq!(has_expires, 1);
    assert_eq!(is_persistent, 1);
    // Secure cookie gets HTTPS scheme + port 443
    assert_eq!(source_scheme, 2);
    assert_eq!(source_port, 443);

    let _ = std::fs::remove_file(&tmp);
  }

  #[test]
  fn test_write_chrome_cookies_session_cookie_not_expired() {
    let tmp = std::env::temp_dir().join(format!("dudu_cookie_test_{}.db", uuid::Uuid::new_v4()));
    create_chrome_cookies_db(&tmp);

    let cookies = vec![UnifiedCookie {
      name: "session".to_string(),
      value: "abc".to_string(),
      domain: ".example.com".to_string(),
      path: "/".to_string(),
      expires: 0, // session cookie
      is_secure: false,
      is_http_only: false,
      same_site: 0,
      creation_time: 1700000000,
      last_accessed: 1700000000,
    }];

    CookieManager::write_chrome_cookies(&tmp, &cookies).unwrap();

    let conn = Connection::open(&tmp).unwrap();
    let (has_expires, is_persistent, source_scheme, source_port): (i32, i32, i32, i32) = conn
      .query_row(
        "SELECT has_expires, is_persistent, source_scheme, source_port
         FROM cookies WHERE name = ?1",
        params!["session"],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
      )
      .unwrap();

    // Session cookie must not be persistent — otherwise Chromium treats
    // expires_utc=0 as 1601-01-01 (immediately expired).
    assert_eq!(has_expires, 0);
    assert_eq!(is_persistent, 0);
    // Non-secure cookie uses HTTP scheme + port 80
    assert_eq!(source_scheme, 1);
    assert_eq!(source_port, 80);

    let _ = std::fs::remove_file(&tmp);
  }

  #[test]
  fn test_write_chrome_cookies_replaces_existing() {
    let tmp = std::env::temp_dir().join(format!("dudu_cookie_test_{}.db", uuid::Uuid::new_v4()));
    create_chrome_cookies_db(&tmp);

    let cookie = UnifiedCookie {
      name: "token".to_string(),
      value: "v1".to_string(),
      domain: ".example.com".to_string(),
      path: "/".to_string(),
      expires: 1800000000,
      is_secure: true,
      is_http_only: false,
      same_site: 1,
      creation_time: 1700000000,
      last_accessed: 1700000000,
    };

    let (inserted, _) =
      CookieManager::write_chrome_cookies(&tmp, std::slice::from_ref(&cookie)).unwrap();
    assert_eq!(inserted, 1);

    let mut updated = cookie.clone();
    updated.value = "v2".to_string();
    let (inserted, replaced) =
      CookieManager::write_chrome_cookies(&tmp, std::slice::from_ref(&updated)).unwrap();
    assert_eq!(inserted, 0);
    assert_eq!(replaced, 1);

    let conn = Connection::open(&tmp).unwrap();
    let (value, encrypted): (String, Vec<u8>) = conn
      .query_row(
        "SELECT value, encrypted_value FROM cookies WHERE name = ?1",
        params!["token"],
        |row| Ok((row.get(0)?, row.get(1)?)),
      )
      .unwrap();
    assert_eq!(value, "v2");
    assert!(encrypted.is_empty());

    let _ = std::fs::remove_file(&tmp);
  }

  /// Wayfern → Camoufox: write cookies to a Chrome DB, read them back, and
  /// verify they land in a Firefox DB with values intact, correct schemeMap,
  /// and non-expired timestamps. This is the path exercised by the
  /// "copy cookies between profiles of different browser types" feature.
  #[test]
  fn test_wayfern_cookies_transfer_to_camoufox() {
    let chrome_db =
      std::env::temp_dir().join(format!("dudu_xbrowser_chrome_{}.db", uuid::Uuid::new_v4()));
    let ff_db = std::env::temp_dir().join(format!("dudu_xbrowser_ff_{}.db", uuid::Uuid::new_v4()));
    create_chrome_cookies_db(&chrome_db);
    create_firefox_cookies_db(&ff_db);

    // Simulate cookies in a Wayfern profile: a persistent cookie and a
    // session cookie, both from a real-world HTTPS site.
    let source_cookies = vec![
      UnifiedCookie {
        name: "c_user".to_string(),
        value: "100012345678".to_string(),
        domain: ".facebook.com".to_string(),
        path: "/".to_string(),
        expires: 1900000000, // persistent, far in the future
        is_secure: true,
        is_http_only: true,
        same_site: 0,
        creation_time: 1700000000,
        last_accessed: 1700000000,
      },
      UnifiedCookie {
        name: "xs".to_string(),
        value: "sessionvalue".to_string(),
        domain: ".facebook.com".to_string(),
        path: "/".to_string(),
        expires: 0, // session cookie
        is_secure: true,
        is_http_only: true,
        same_site: 1,
        creation_time: 1700000000,
        last_accessed: 1700000000,
      },
    ];
    CookieManager::write_chrome_cookies(&chrome_db, &source_cookies).unwrap();

    // Read back from the Chrome DB (as if reading from the Wayfern profile).
    let from_chrome = CookieManager::read_chrome_cookies("test", &chrome_db, None).unwrap();
    assert_eq!(from_chrome.len(), 2);
    let c_user_src = from_chrome.iter().find(|c| c.name == "c_user").unwrap();
    assert_eq!(c_user_src.value, "100012345678");
    let xs_src = from_chrome.iter().find(|c| c.name == "xs").unwrap();
    assert_eq!(xs_src.value, "sessionvalue");

    // Write them into the Camoufox (Firefox) DB.
    let (inserted, replaced) = CookieManager::write_firefox_cookies(&ff_db, &from_chrome).unwrap();
    assert_eq!(inserted, 2);
    assert_eq!(replaced, 0);

    // Read back from Firefox and verify values survived the round trip.
    let from_ff = CookieManager::read_firefox_cookies(&ff_db).unwrap();
    assert_eq!(from_ff.len(), 2);
    let c_user = from_ff.iter().find(|c| c.name == "c_user").unwrap();
    assert_eq!(c_user.value, "100012345678");
    assert_eq!(c_user.domain, ".facebook.com");
    assert!(c_user.is_secure);
    assert!(c_user.is_http_only);
    let xs = from_ff.iter().find(|c| c.name == "xs").unwrap();
    assert_eq!(xs.value, "sessionvalue");

    // Raw DB checks against the Firefox schema — these would catch the bugs
    // that caused issue #265 on the Chrome path (plaintext, correct expiry,
    // correct schemeMap).
    let conn = Connection::open(&ff_db).unwrap();
    let now = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .unwrap()
      .as_secs() as i64;

    let (c_user_expiry, c_user_scheme): (i64, i32) = conn
      .query_row(
        "SELECT expiry, schemeMap FROM moz_cookies WHERE name = ?1",
        params!["c_user"],
        |row| Ok((row.get(0)?, row.get(1)?)),
      )
      .unwrap();
    assert!(
      c_user_expiry > now,
      "persistent cookie must not be expired in firefox (expiry={c_user_expiry}, now={now})"
    );
    assert_eq!(c_user_scheme, 2, "HTTPS cookie must have schemeMap=2");

    let (xs_expiry, xs_scheme): (i64, i32) = conn
      .query_row(
        "SELECT expiry, schemeMap FROM moz_cookies WHERE name = ?1",
        params!["xs"],
        |row| Ok((row.get(0)?, row.get(1)?)),
      )
      .unwrap();
    assert!(
      xs_expiry > now,
      "session cookie must be rewritten to a future expiry (got {xs_expiry}, now={now})"
    );
    assert_eq!(xs_scheme, 2);

    let _ = std::fs::remove_file(&chrome_db);
    let _ = std::fs::remove_file(&ff_db);
  }

  /// Camoufox → Wayfern: the reverse direction. Ensures the Chrome writer
  /// still produces plaintext values / empty encrypted_value when fed cookies
  /// that originated in Firefox.
  #[test]
  fn test_camoufox_cookies_transfer_to_wayfern() {
    let ff_db =
      std::env::temp_dir().join(format!("dudu_xbrowser_rev_ff_{}.db", uuid::Uuid::new_v4()));
    let chrome_db = std::env::temp_dir().join(format!(
      "dudu_xbrowser_rev_chrome_{}.db",
      uuid::Uuid::new_v4()
    ));
    create_firefox_cookies_db(&ff_db);
    create_chrome_cookies_db(&chrome_db);

    let source_cookies = vec![UnifiedCookie {
      name: "sessionid".to_string(),
      value: "abc123def456".to_string(),
      domain: ".example.com".to_string(),
      path: "/".to_string(),
      expires: 1900000000,
      is_secure: true,
      is_http_only: false,
      same_site: 1,
      creation_time: 1700000000,
      last_accessed: 1700000000,
    }];
    CookieManager::write_firefox_cookies(&ff_db, &source_cookies).unwrap();

    let from_ff = CookieManager::read_firefox_cookies(&ff_db).unwrap();
    assert_eq!(from_ff.len(), 1);
    assert_eq!(from_ff[0].value, "abc123def456");

    CookieManager::write_chrome_cookies(&chrome_db, &from_ff).unwrap();

    let from_chrome = CookieManager::read_chrome_cookies("test", &chrome_db, None).unwrap();
    assert_eq!(from_chrome.len(), 1);
    assert_eq!(from_chrome[0].value, "abc123def456");

    // Verify the raw DB state on the Chrome side — plaintext value, empty
    // encrypted_value, persistent, HTTPS.
    let conn = Connection::open(&chrome_db).unwrap();
    let (value, encrypted, is_persistent, source_scheme): (String, Vec<u8>, i32, i32) = conn
      .query_row(
        "SELECT value, encrypted_value, is_persistent, source_scheme
         FROM cookies WHERE name = ?1",
        params!["sessionid"],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
      )
      .unwrap();
    assert_eq!(value, "abc123def456");
    assert!(encrypted.is_empty());
    assert_eq!(is_persistent, 1);
    assert_eq!(source_scheme, 2);

    let _ = std::fs::remove_file(&ff_db);
    let _ = std::fs::remove_file(&chrome_db);
  }

  /// Regression: decrypting a real v10-encrypted Chromium cookie with the
  /// correct PBKDF2 iterations and the `SHA-256(host_key)` integrity-prefix
  /// strip. Captured from a real Wayfern profile:
  ///   host_key = ".github.com"
  ///   name     = "_octo"
  ///   password = "OSfgzI5GUqy/pK4ANrYugw=="   (contents of os_crypt_key)
  ///   value    = "GH1.1.2077424036.1774792325"
  ///
  /// If PBKDF2 iterations or the host-hash prefix handling ever regress,
  /// this test fails and we instantly know why all copied cookies end up
  /// with empty values — which is exactly the bug that shipped and made
  /// issue-265-style silent failures reappear.
  #[test]
  #[cfg(target_os = "macos")]
  fn test_decrypt_v10_cookie_with_real_vector() {
    let profile_dir =
      std::env::temp_dir().join(format!("dudu_decrypt_vector_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&profile_dir).unwrap();
    std::fs::write(
      profile_dir.join("os_crypt_key"),
      b"OSfgzI5GUqy/pK4ANrYugw==",
    )
    .unwrap();

    let key = chrome_decrypt::get_encryption_key(&profile_dir)
      .expect("should derive key from os_crypt_key file");

    let encrypted_hex = "76313077ad5b27e78f685a6ccc7b92a8a242e279e54b8d2ba8e55b433ca7e2421bec52369e29a57b593c02c839f50962245da3ed8617dce142fff67778950a271d2c07";
    let encrypted: Vec<u8> = (0..encrypted_hex.len())
      .step_by(2)
      .map(|i| u8::from_str_radix(&encrypted_hex[i..i + 2], 16).unwrap())
      .collect();

    let decrypted = chrome_decrypt::decrypt(&encrypted, ".github.com", &key)
      .expect("decryption must succeed with correct key and host");
    assert_eq!(decrypted, "GH1.1.2077424036.1774792325");

    let _ = std::fs::remove_dir_all(&profile_dir);
  }

  /// Sanity: decrypting with the wrong host_key (hash mismatch) must not
  /// return a half-garbage value — it should fall back to the full
  /// decrypted bytes, which for a modern cookie includes the 32-byte hash
  /// prefix and therefore won't be valid UTF-8 → `None`.
  #[test]
  #[cfg(target_os = "macos")]
  fn test_decrypt_with_wrong_host_returns_none_or_raw() {
    let profile_dir =
      std::env::temp_dir().join(format!("dudu_decrypt_wrong_host_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&profile_dir).unwrap();
    std::fs::write(
      profile_dir.join("os_crypt_key"),
      b"OSfgzI5GUqy/pK4ANrYugw==",
    )
    .unwrap();

    let key = chrome_decrypt::get_encryption_key(&profile_dir).unwrap();
    let encrypted_hex = "76313077ad5b27e78f685a6ccc7b92a8a242e279e54b8d2ba8e55b433ca7e2421bec52369e29a57b593c02c839f50962245da3ed8617dce142fff67778950a271d2c07";
    let encrypted: Vec<u8> = (0..encrypted_hex.len())
      .step_by(2)
      .map(|i| u8::from_str_radix(&encrypted_hex[i..i + 2], 16).unwrap())
      .collect();

    // Wrong host: the prefix won't match, so we fall through to
    // `String::from_utf8(full_decrypted)` which fails on the binary hash
    // bytes and returns `None`. Either way, we must NOT return the real
    // value "GH1.1.2077424036.1774792325".
    let result = chrome_decrypt::decrypt(&encrypted, ".facebook.com", &key);
    assert!(
      result.as_deref() != Some("GH1.1.2077424036.1774792325"),
      "decrypt must not return the real cookie value when host_key is wrong"
    );

    let _ = std::fs::remove_dir_all(&profile_dir);
  }

  /// Regression: a brand-new Wayfern profile has no `Default/Cookies` file
  /// yet (Chromium only writes it on first launch). Copying/importing into
  /// such a profile must create the file on demand.
  #[test]
  fn test_create_empty_chrome_cookies_db_then_write() {
    let dir = std::env::temp_dir().join(format!("dudu_empty_chrome_{}", uuid::Uuid::new_v4()));
    let db_path = dir.join("Default").join("Cookies");
    assert!(!db_path.exists());

    CookieManager::create_empty_chrome_cookies_db(&db_path).unwrap();
    assert!(db_path.exists());

    // Round-trip: write a cookie into the freshly created DB, read it back.
    let cookies = vec![UnifiedCookie {
      name: "auth".to_string(),
      value: "token123".to_string(),
      domain: ".example.com".to_string(),
      path: "/".to_string(),
      expires: 1900000000,
      is_secure: true,
      is_http_only: true,
      same_site: 0,
      creation_time: 1700000000,
      last_accessed: 1700000000,
    }];
    let (inserted, replaced) = CookieManager::write_chrome_cookies(&db_path, &cookies).unwrap();
    assert_eq!(inserted, 1);
    assert_eq!(replaced, 0);

    let read = CookieManager::read_chrome_cookies("test", &db_path, None).unwrap();
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].value, "token123");

    // Schema sanity: `meta` table with version row exists so Chromium's
    // cookie store migration code can upgrade this on first launch.
    let conn = Connection::open(&db_path).unwrap();
    let version: String = conn
      .query_row("SELECT value FROM meta WHERE key = 'version'", [], |row| {
        row.get(0)
      })
      .unwrap();
    assert!(!version.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
  }

  /// Same regression, Firefox side: a fresh Camoufox profile has no
  /// `cookies.sqlite` until the browser launches.
  #[test]
  fn test_create_empty_firefox_cookies_db_then_write() {
    let dir = std::env::temp_dir().join(format!("dudu_empty_ff_{}", uuid::Uuid::new_v4()));
    let db_path = dir.join("cookies.sqlite");
    assert!(!db_path.exists());

    CookieManager::create_empty_firefox_cookies_db(&db_path).unwrap();
    assert!(db_path.exists());

    let cookies = vec![UnifiedCookie {
      name: "sid".to_string(),
      value: "ff-session".to_string(),
      domain: ".example.org".to_string(),
      path: "/".to_string(),
      expires: 1900000000,
      is_secure: true,
      is_http_only: false,
      same_site: 1,
      creation_time: 1700000000,
      last_accessed: 1700000000,
    }];
    let (inserted, _) = CookieManager::write_firefox_cookies(&db_path, &cookies).unwrap();
    assert_eq!(inserted, 1);

    let read = CookieManager::read_firefox_cookies(&db_path).unwrap();
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].value, "ff-session");

    let _ = std::fs::remove_dir_all(&dir);
  }
}
