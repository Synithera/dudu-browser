use crate::api_client::is_browser_version_nightly;
use crate::browser::{create_browser, BrowserType, ProxySettings};
use crate::camoufox_manager::CamoufoxConfig;
use crate::cloud_auth::CLOUD_AUTH;
use crate::cookie_manager::CookieManager;
use crate::downloaded_browsers_registry::DownloadedBrowsersRegistry;
use crate::events;
use crate::profile::types::{get_host_os, BrowserProfile, SyncMode};
use crate::proxy_manager::PROXY_MANAGER;
use crate::wayfern_manager::WayfernConfig;
use std::collections::HashSet;
use std::fs::{self, create_dir_all};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use sysinfo::{Pid, ProcessRefreshKind, RefreshKind, System};
use url::Url;

#[derive(Debug, serde::Serialize)]
pub struct ExportProfilesResult {
  pub exported_count: usize,
  pub destination_path: String,
  pub profile_names: Vec<String>,
}

#[derive(Debug, serde::Serialize)]
pub struct ImportProfilesResult {
  pub imported_count: usize,
  pub profile_names: Vec<String>,
}

#[derive(Debug, serde::Serialize)]
pub struct ProfileExportPreview {
  pub schema_version: u32,
  pub exported_at: u64,
  pub app_version: String,
  pub profiles: Vec<ProfileExportPreviewProfile>,
}

#[derive(Debug, serde::Serialize)]
pub struct ProfileExportPreviewProfile {
  pub id: String,
  pub name: String,
  pub import_name: String,
  pub browser: String,
  pub version: String,
  pub has_profile_data: bool,
  pub password_protected: bool,
  pub ephemeral: bool,
  pub name_conflict: bool,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct ExportProfilesManifest {
  schema_version: u32,
  exported_at: u64,
  app_version: String,
  profiles: Vec<ExportedProfileManifest>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct ExportedProfileManifest {
  id: String,
  name: String,
  browser: String,
  version: String,
  has_profile_data: bool,
  password_protected: bool,
  ephemeral: bool,
}

fn profile_supports_cookie_archive(browser: &str) -> bool {
  matches!(browser, "camoufox" | "wayfern")
}

fn err_code(code: &'static str) -> String {
  serde_json::json!({ "code": code }).to_string()
}

fn err_with(code: &'static str, params: &[(&str, String)]) -> String {
  let mut map = serde_json::Map::new();
  for (k, v) in params {
    map.insert((*k).to_string(), serde_json::Value::String(v.clone()));
  }
  serde_json::json!({ "code": code, "params": serde_json::Value::Object(map) }).to_string()
}

fn atomic_write(path: &Path, data: &[u8]) -> std::io::Result<()> {
  let tmp = path.with_extension(match path.extension().and_then(|e| e.to_str()) {
    Some(ext) => format!("{ext}.tmp"),
    None => "tmp".to_string(),
  });
  {
    let mut f = fs::File::create(&tmp)?;
    use std::io::Write;
    f.write_all(data)?;
    f.sync_all()?;
  }
  fs::rename(&tmp, path)
}

pub struct ProfileManager {
  camoufox_manager: &'static crate::camoufox_manager::CamoufoxManager,
  wayfern_manager: &'static crate::wayfern_manager::WayfernManager,
}

impl ProfileManager {
  fn new() -> Self {
    Self {
      camoufox_manager: crate::camoufox_manager::CamoufoxManager::instance(),
      wayfern_manager: crate::wayfern_manager::WayfernManager::instance(),
    }
  }

  pub fn instance() -> &'static ProfileManager {
    &PROFILE_MANAGER
  }

  pub fn get_profiles_dir(&self) -> PathBuf {
    crate::app_dirs::profiles_dir()
  }

  pub fn get_binaries_dir(&self) -> PathBuf {
    crate::app_dirs::binaries_dir()
  }

  fn normalize_launch_hook(
    launch_hook: Option<String>,
  ) -> Result<Option<String>, Box<dyn std::error::Error>> {
    let Some(raw) = launch_hook else {
      return Ok(None);
    };

    let trimmed = raw.trim();
    if trimmed.is_empty() {
      return Ok(None);
    }

    let parsed = Url::parse(trimmed).map_err(|e| format!("Invalid launch hook URL: {e}"))?;
    match parsed.scheme() {
      "http" | "https" => Ok(Some(parsed.to_string())),
      _ => Err("Launch hook URL must use http or https".into()),
    }
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn create_profile_with_group(
    &self,
    app_handle: &tauri::AppHandle,
    name: &str,
    browser: &str,
    version: &str,
    release_type: &str,
    proxy_id: Option<String>,
    vpn_id: Option<String>,
    camoufox_config: Option<CamoufoxConfig>,
    wayfern_config: Option<WayfernConfig>,
    group_id: Option<String>,
    ephemeral: bool,
    dns_blocklist: Option<String>,
    launch_hook: Option<String>,
  ) -> Result<BrowserProfile, Box<dyn std::error::Error>> {
    if proxy_id.is_some() && vpn_id.is_some() {
      return Err("Cannot set both proxy_id and vpn_id".into());
    }

    let launch_hook = Self::normalize_launch_hook(launch_hook)?;

    // Sync cloud proxy credentials if the profile uses a cloud or cloud-derived proxy
    if let Some(ref pid) = proxy_id {
      if PROXY_MANAGER.is_cloud_or_derived(pid) || pid == crate::proxy_manager::CLOUD_PROXY_ID {
        log::info!("Syncing cloud proxy credentials before profile creation");
        CLOUD_AUTH.sync_cloud_proxy().await;
      }
    }

    log::info!("Attempting to create profile: {name}");

    // Check if a profile with this name already exists (case insensitive)
    let existing_profiles = self.list_profiles()?;
    if existing_profiles
      .iter()
      .any(|p| p.name.to_lowercase() == name.to_lowercase())
    {
      return Err(format!("Profile with name '{name}' already exists").into());
    }

    // Generate a new UUID for this profile
    let profile_id = uuid::Uuid::new_v4();
    let profiles_dir = self.get_profiles_dir();
    let profile_uuid_dir = profiles_dir.join(profile_id.to_string());
    let profile_data_dir = profile_uuid_dir.join("profile");
    let profile_file = profile_uuid_dir.join("metadata.json");

    // Create profile directory with UUID and profile subdirectory
    create_dir_all(&profile_uuid_dir)?;
    if !ephemeral {
      create_dir_all(&profile_data_dir)?;
    }

    // For Camoufox profiles, generate fingerprint during creation
    let final_camoufox_config = if browser == "camoufox" {
      let mut config = camoufox_config.unwrap_or_else(|| {
        log::info!("Creating default Camoufox config for profile: {name}");
        crate::camoufox_manager::CamoufoxConfig::default()
      });

      // Pass upstream proxy information to config for fingerprint generation
      if let Some(proxy_id_ref) = &proxy_id {
        if let Some(proxy_settings) = PROXY_MANAGER.get_proxy_settings_by_id(proxy_id_ref) {
          // For fingerprint generation, pass upstream proxy directly with credentials if present
          let proxy_url = if let (Some(username), Some(password)) =
            (&proxy_settings.username, &proxy_settings.password)
          {
            format!(
              "{}://{}:{}@{}:{}",
              proxy_settings.proxy_type.to_lowercase(),
              username,
              password,
              proxy_settings.host,
              proxy_settings.port
            )
          } else {
            format!(
              "{}://{}:{}",
              proxy_settings.proxy_type.to_lowercase(),
              proxy_settings.host,
              proxy_settings.port
            )
          };
          config.proxy = Some(proxy_url);
          log::info!(
            "Using upstream proxy for Camoufox fingerprint generation: {}://{}:{}",
            proxy_settings.proxy_type.to_lowercase(),
            proxy_settings.host,
            proxy_settings.port
          );
        }
      }

      // Generate fingerprint if not already provided
      if config.fingerprint.is_none() {
        log::info!("Generating fingerprint for Camoufox profile: {name}");

        // Use the camoufox launcher to generate the config

        // Create a temporary profile for fingerprint generation
        let temp_profile = BrowserProfile {
          id: uuid::Uuid::new_v4(),
          name: name.to_string(),
          browser: browser.to_string(),
          version: version.to_string(),
          proxy_id: proxy_id.clone(),
          vpn_id: None,
          launch_hook: launch_hook.clone(),
          process_id: None,
          last_launch: None,
          release_type: release_type.to_string(),
          camoufox_config: None,
          wayfern_config: None,
          group_id: group_id.clone(),
          tags: Vec::new(),
          note: None,
          sync_mode: SyncMode::Disabled,
          encryption_salt: None,
          last_sync: None,
          host_os: None,
          ephemeral: false,
          extension_group_id: None,
          proxy_bypass_rules: Vec::new(),
          created_by_id: None,
          created_by_email: None,
          dns_blocklist: None,
          password_protected: false,
          created_at: None,
        };

        match self
          .camoufox_manager
          .generate_fingerprint_config(app_handle, &temp_profile, &config)
          .await
        {
          Ok(generated_fingerprint) => {
            config.fingerprint = Some(generated_fingerprint);
            log::info!("Successfully generated fingerprint for profile: {name}");
          }
          Err(e) => {
            return Err(
              format!("Failed to generate fingerprint for Camoufox profile '{name}': {e}").into(),
            );
          }
        }
      } else {
        log::info!("Using provided fingerprint for Camoufox profile: {name}");
      }

      // Clear the proxy from config after fingerprint generation
      // Browser launch should always use local proxy, never direct to upstream
      config.proxy = None;

      Some(config)
    } else {
      camoufox_config.clone()
    };

    // For Wayfern profiles, generate fingerprint during creation
    let final_wayfern_config = if browser == "wayfern" {
      let mut config = wayfern_config.unwrap_or_else(|| {
        log::info!("Creating default Wayfern config for profile: {name}");
        crate::wayfern_manager::WayfernConfig::default()
      });

      // Always ensure executable_path is set to the user's binary location
      // Pass upstream proxy information to config for fingerprint generation
      if let Some(proxy_id_ref) = &proxy_id {
        if let Some(proxy_settings) = PROXY_MANAGER.get_proxy_settings_by_id(proxy_id_ref) {
          let proxy_url = if let (Some(username), Some(password)) =
            (&proxy_settings.username, &proxy_settings.password)
          {
            format!(
              "{}://{}:{}@{}:{}",
              proxy_settings.proxy_type.to_lowercase(),
              username,
              password,
              proxy_settings.host,
              proxy_settings.port
            )
          } else {
            format!(
              "{}://{}:{}",
              proxy_settings.proxy_type.to_lowercase(),
              proxy_settings.host,
              proxy_settings.port
            )
          };
          config.proxy = Some(proxy_url);
          log::info!(
            "Using upstream proxy for Wayfern fingerprint generation: {}://{}:{}",
            proxy_settings.proxy_type.to_lowercase(),
            proxy_settings.host,
            proxy_settings.port
          );
        }
      }

      // Generate fingerprint if not already provided
      if config.fingerprint.is_none() {
        log::info!("Generating fingerprint for Wayfern profile: {name}");

        // Create a temporary profile for fingerprint generation
        let temp_profile = BrowserProfile {
          id: uuid::Uuid::new_v4(),
          name: name.to_string(),
          browser: browser.to_string(),
          version: version.to_string(),
          proxy_id: proxy_id.clone(),
          vpn_id: None,
          launch_hook: launch_hook.clone(),
          process_id: None,
          last_launch: None,
          release_type: release_type.to_string(),
          camoufox_config: None,
          wayfern_config: None,
          group_id: group_id.clone(),
          tags: Vec::new(),
          note: None,
          sync_mode: SyncMode::Disabled,
          encryption_salt: None,
          last_sync: None,
          host_os: None,
          ephemeral: false,
          extension_group_id: None,
          proxy_bypass_rules: Vec::new(),
          created_by_id: None,
          created_by_email: None,
          dns_blocklist: None,
          password_protected: false,
          created_at: None,
        };

        match self
          .wayfern_manager
          .generate_fingerprint_config(app_handle, &temp_profile, &config)
          .await
        {
          Ok(generated_fingerprint) => {
            config.fingerprint = Some(generated_fingerprint);
            log::info!("Successfully generated fingerprint for Wayfern profile: {name}");
          }
          Err(e) => {
            return Err(
              format!("Failed to generate fingerprint for Wayfern profile '{name}': {e}").into(),
            );
          }
        }
      } else {
        log::info!("Using provided fingerprint for Wayfern profile: {name}");
      }

      // Clear the proxy from config after fingerprint generation
      config.proxy = None;

      Some(config)
    } else {
      wayfern_config.clone()
    };

    let profile = BrowserProfile {
      id: profile_id,
      name: name.to_string(),
      browser: browser.to_string(),
      version: version.to_string(),
      proxy_id: proxy_id.clone(),
      vpn_id: vpn_id.clone(),
      launch_hook,
      process_id: None,
      last_launch: None,
      release_type: release_type.to_string(),
      camoufox_config: final_camoufox_config,
      wayfern_config: final_wayfern_config,
      group_id: group_id.clone(),
      tags: Vec::new(),
      note: None,
      sync_mode: SyncMode::Disabled,
      encryption_salt: None,
      last_sync: None,
      host_os: Some(get_host_os()),
      ephemeral,
      extension_group_id: None,
      proxy_bypass_rules: Vec::new(),
      created_by_id: None,
      created_by_email: None,
      dns_blocklist,
      password_protected: false,
      created_at: Some(
        std::time::SystemTime::now()
          .duration_since(std::time::UNIX_EPOCH)
          .map(|d| d.as_secs())
          .unwrap_or(0),
      ),
    };

    // Save profile info
    self.save_profile(&profile)?;

    // Verify the profile was saved correctly
    if !profile_file.exists() {
      return Err(format!("Failed to create profile file for '{name}'").into());
    }

    log::info!("Profile '{name}' created successfully with ID: {profile_id}");

    // Create user.js with common Firefox preferences and apply proxy settings if provided
    // Skip for ephemeral profiles since the data dir is created at launch time
    if !ephemeral {
      if let Some(proxy_id_ref) = &proxy_id {
        if let Some(proxy_settings) = PROXY_MANAGER.get_proxy_settings_by_id(proxy_id_ref) {
          self.apply_proxy_settings_to_profile(&profile_data_dir, &proxy_settings, None)?;
        } else {
          // Proxy ID provided but not found, disable proxy
          self.disable_proxy_settings_in_profile(&profile_data_dir)?;
        }
      } else {
        // Create user.js with common Firefox preferences but no proxy
        self.disable_proxy_settings_in_profile(&profile_data_dir)?;
      }
    }

    // Emit profile creation event
    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Warning: Failed to emit profiles-changed event: {e}");
    }

    Ok(profile)
  }

  pub fn save_profile(&self, profile: &BrowserProfile) -> Result<(), Box<dyn std::error::Error>> {
    let profiles_dir = self.get_profiles_dir();
    let profile_uuid_dir = profiles_dir.join(profile.id.to_string());
    let profile_file = profile_uuid_dir.join("metadata.json");

    // Ensure the UUID directory exists
    create_dir_all(&profile_uuid_dir)?;

    let json = serde_json::to_string_pretty(profile)?;
    atomic_write(&profile_file, json.as_bytes())?;

    // Update tag suggestions after any save
    let _ = crate::tag_manager::TAG_MANAGER.lock().map(|tm| {
      let _ = tm.rebuild_from_profiles(&self.list_profiles().unwrap_or_default());
    });

    Ok(())
  }

  pub fn list_profiles(&self) -> Result<Vec<BrowserProfile>, Box<dyn std::error::Error>> {
    let profiles_dir = self.get_profiles_dir();
    if !profiles_dir.exists() {
      return Ok(vec![]);
    }

    let mut profiles = Vec::new();
    for entry in fs::read_dir(profiles_dir)? {
      let entry = entry?;
      let path = entry.path();

      // Look for UUID directories containing metadata.json
      if path.is_dir() {
        let metadata_file = path.join("metadata.json");
        if metadata_file.exists() {
          let content = match fs::read_to_string(&metadata_file) {
            Ok(c) => c,
            Err(e) => {
              log::warn!(
                "Skipping profile at {}: failed to read metadata.json: {e}",
                path.display()
              );
              continue;
            }
          };
          let mut profile: BrowserProfile = match serde_json::from_str(&content) {
            Ok(p) => p,
            Err(e) => {
              log::warn!(
                "Skipping profile at {}: invalid metadata.json: {e}",
                path.display()
              );
              continue;
            }
          };

          // Backfill host_os from browser config for profiles created before
          // the field existed (or synced without it).
          if profile.host_os.is_none() {
            let inferred_os = profile.resolved_os().map(str::to_string);
            if let Some(os) = inferred_os {
              profile.host_os = Some(os);
              if let Ok(json) = serde_json::to_string_pretty(&profile) {
                let _ = atomic_write(&metadata_file, json.as_bytes());
              }
            }
          }

          profiles.push(profile);
        }
      }
    }

    Ok(profiles)
  }

  pub fn export_profiles(
    &self,
    profile_ids: Vec<String>,
    destination_path: PathBuf,
  ) -> Result<ExportProfilesResult, String> {
    if profile_ids.is_empty() {
      return Err(err_code("PROFILE_EXPORT_EMPTY"));
    }

    if destination_path.as_os_str().is_empty() {
      return Err(err_code("INVALID_EXPORT_DESTINATION"));
    }

    if let Some(parent) = destination_path.parent() {
      if !parent.as_os_str().is_empty() {
        create_dir_all(parent).map_err(|_| err_code("INVALID_EXPORT_DESTINATION"))?;
      }
    }

    let profiles_dir = self.get_profiles_dir();
    let profiles = self
      .list_profiles()
      .map_err(|e| err_with("PROFILE_EXPORT_FAILED", &[("detail", e.to_string())]))?;
    let mut selected_profiles = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for profile_id in profile_ids {
      let profile_uuid =
        uuid::Uuid::parse_str(&profile_id).map_err(|_| err_code("INVALID_PROFILE_ID"))?;
      if !seen.insert(profile_uuid) {
        continue;
      }
      let profile = profiles
        .iter()
        .find(|p| p.id == profile_uuid)
        .cloned()
        .ok_or_else(|| err_code("PROFILE_NOT_FOUND"))?;
      if profile.process_id.is_some() && !profile.is_cross_os() {
        return Err(err_with(
          "PROFILE_RUNNING",
          &[("name", profile.name.clone())],
        ));
      }
      selected_profiles.push(profile);
    }

    let temp_path = destination_path.with_extension(match destination_path.extension() {
      Some(ext) => format!("{}.tmp", ext.to_string_lossy()),
      None => "tmp".to_string(),
    });

    let write_result = (|| -> Result<(), Box<dyn std::error::Error>> {
      let file = fs::File::create(&temp_path)?;
      let writer = BufWriter::new(file);
      let mut zip = zip::ZipWriter::new(writer);
      let options = zip::write::FileOptions::<()>::default()
        .compression_method(zip::CompressionMethod::Deflated);

      let exported_at = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
      let manifest_profiles: Vec<ExportedProfileManifest> = selected_profiles
        .iter()
        .map(|profile| {
          let profile_data_dir = profile.get_profile_data_path(&profiles_dir);
          ExportedProfileManifest {
            id: profile.id.to_string(),
            name: profile.name.clone(),
            browser: profile.browser.clone(),
            version: profile.version.clone(),
            has_profile_data: profile_data_dir.is_dir(),
            password_protected: profile.password_protected,
            ephemeral: profile.ephemeral,
          }
        })
        .collect();
      let manifest = ExportProfilesManifest {
        schema_version: 1,
        exported_at,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        profiles: manifest_profiles,
      };

      zip.start_file("manifest.json", options)?;
      zip.write_all(serde_json::to_string_pretty(&manifest)?.as_bytes())?;

      for profile in &selected_profiles {
        let profile_root_name = format!("profiles/{}/", profile.id);
        zip.add_directory(&profile_root_name, options)?;

        let metadata_path = profiles_dir
          .join(profile.id.to_string())
          .join("metadata.json");
        if metadata_path.is_file() {
          zip.start_file(format!("{profile_root_name}metadata.json"), options)?;
          let metadata = fs::read(&metadata_path)?;
          zip.write_all(&metadata)?;
        } else {
          zip.start_file(format!("{profile_root_name}metadata.json"), options)?;
          zip.write_all(serde_json::to_string_pretty(profile)?.as_bytes())?;
        }

        let profile_data_dir = profile.get_profile_data_path(&profiles_dir);
        if profile_data_dir.is_dir() {
          zip.add_directory(format!("{profile_root_name}profile/"), options)?;
          Self::add_directory_to_zip(
            &mut zip,
            &profile_data_dir,
            &profile_data_dir,
            &format!("{profile_root_name}profile"),
            options,
          )?;
        }

        if profile_supports_cookie_archive(&profile.browser) {
          match CookieManager::export_cookies_for_archive(profile, &profiles_dir) {
            Ok(Some(cookies_json)) => {
              zip.start_file(format!("{profile_root_name}cookies.json"), options)?;
              zip.write_all(cookies_json.as_bytes())?;
            }
            Ok(None) => {
              log::warn!(
                "Skipped normalized cookies.json for profile {} (ID: {}) because not all cookies could be decrypted",
                profile.name,
                profile.id
              );
            }
            Err(e) => {
              log::warn!(
                "Failed to export cookies for profile {} (ID: {}): {}",
                profile.name,
                profile.id,
                e
              );
            }
          }
        }
      }

      zip.finish()?;
      Ok(())
    })();

    if let Err(e) = write_result {
      let _ = fs::remove_file(&temp_path);
      return Err(err_with(
        "PROFILE_EXPORT_FAILED",
        &[("detail", e.to_string())],
      ));
    }

    if destination_path.exists() {
      fs::remove_file(&destination_path).map_err(|e| {
        let _ = fs::remove_file(&temp_path);
        err_with("PROFILE_EXPORT_FAILED", &[("detail", e.to_string())])
      })?;
    }
    fs::rename(&temp_path, &destination_path).map_err(|e| {
      let _ = fs::remove_file(&temp_path);
      err_with("PROFILE_EXPORT_FAILED", &[("detail", e.to_string())])
    })?;

    Ok(ExportProfilesResult {
      exported_count: selected_profiles.len(),
      destination_path: destination_path.to_string_lossy().to_string(),
      profile_names: selected_profiles
        .into_iter()
        .map(|profile| profile.name)
        .collect(),
    })
  }

  pub fn inspect_profile_export(
    &self,
    archive_path: PathBuf,
  ) -> Result<ProfileExportPreview, String> {
    let mut archive = Self::open_profile_export_archive(&archive_path)?;
    Self::validate_zip_entry_paths(&mut archive)?;
    let manifest = Self::read_profile_export_manifest(&mut archive)?;
    let existing_profiles = self
      .list_profiles()
      .map_err(|e| err_with("PROFILE_IMPORT_FAILED", &[("detail", e.to_string())]))?;
    let mut used_names = Self::profile_name_set(existing_profiles.iter().map(|p| p.name.as_str()));

    let profiles = manifest
      .profiles
      .iter()
      .map(|profile| {
        let (import_name, name_conflict) =
          Self::unique_import_profile_name(&profile.name, &mut used_names);
        ProfileExportPreviewProfile {
          id: profile.id.clone(),
          name: profile.name.clone(),
          import_name,
          browser: profile.browser.clone(),
          version: profile.version.clone(),
          has_profile_data: profile.has_profile_data,
          password_protected: profile.password_protected,
          ephemeral: profile.ephemeral,
          name_conflict,
        }
      })
      .collect();

    Ok(ProfileExportPreview {
      schema_version: manifest.schema_version,
      exported_at: manifest.exported_at,
      app_version: manifest.app_version,
      profiles,
    })
  }

  pub fn import_profiles(&self, archive_path: PathBuf) -> Result<ImportProfilesResult, String> {
    let mut archive = Self::open_profile_export_archive(&archive_path)?;
    Self::validate_zip_entry_paths(&mut archive)?;
    let manifest = Self::read_profile_export_manifest(&mut archive)?;
    let profiles_dir = self.get_profiles_dir();
    let existing_profiles = self
      .list_profiles()
      .map_err(|e| err_with("PROFILE_IMPORT_FAILED", &[("detail", e.to_string())]))?;
    let mut used_names = Self::profile_name_set(existing_profiles.iter().map(|p| p.name.as_str()));
    let valid_proxy_ids: HashSet<String> = PROXY_MANAGER
      .get_stored_proxies()
      .into_iter()
      .map(|proxy| proxy.id)
      .collect();
    let valid_vpn_ids: HashSet<String> = crate::vpn::VPN_STORAGE
      .lock()
      .ok()
      .and_then(|storage| storage.list_configs().ok())
      .unwrap_or_default()
      .into_iter()
      .map(|vpn| vpn.id)
      .collect();
    let valid_group_ids: HashSet<String> = crate::group_manager::GROUP_MANAGER
      .lock()
      .ok()
      .and_then(|manager| manager.get_all_groups().ok())
      .unwrap_or_default()
      .into_iter()
      .map(|group| group.id)
      .collect();
    let valid_extension_group_ids: HashSet<String> = crate::extension_manager::EXTENSION_MANAGER
      .lock()
      .ok()
      .and_then(|manager| manager.list_groups().ok())
      .unwrap_or_default()
      .into_iter()
      .map(|group| group.id)
      .collect();

    let mut imported_profiles = Vec::new();

    for exported_profile in &manifest.profiles {
      let metadata_entry = format!("profiles/{}/metadata.json", exported_profile.id);
      let metadata = Self::read_zip_text_entry(&mut archive, &metadata_entry)?;
      let mut profile: BrowserProfile = serde_json::from_str(&metadata).map_err(|e| {
        err_with(
          "PROFILE_IMPORT_FAILED",
          &[("detail", format!("Invalid profile metadata: {e}"))],
        )
      })?;

      let new_id = uuid::Uuid::new_v4();
      let (import_name, _) = Self::unique_import_profile_name(&profile.name, &mut used_names);
      profile.id = new_id;
      profile.name = import_name;
      profile.process_id = None;
      profile.last_launch = None;
      profile.host_os = Some(get_host_os());
      if let Some(config) = profile.wayfern_config.as_mut() {
        config.os = Some(get_host_os());
      }
      Self::clear_invalid_profile_references(
        &mut profile,
        &valid_proxy_ids,
        &valid_vpn_ids,
        &valid_group_ids,
        &valid_extension_group_ids,
      );

      let profile_uuid_dir = profiles_dir.join(profile.id.to_string());
      let profile_data_dir = profile.get_profile_data_path(&profiles_dir);
      let import_result = (|| -> Result<(), Box<dyn std::error::Error>> {
        create_dir_all(&profile_uuid_dir)?;
        if exported_profile.has_profile_data {
          Self::extract_profile_data_from_zip(
            &mut archive,
            &format!("profiles/{}/profile/", exported_profile.id),
            &profile_data_dir,
          )?;
        } else if !profile.ephemeral {
          create_dir_all(&profile_data_dir)?;
        }

        if profile_supports_cookie_archive(&profile.browser) {
          let cookies_entry = format!("profiles/{}/cookies.json", exported_profile.id);
          if let Some(cookies_json) =
            Self::read_zip_text_entry_optional(&mut archive, &cookies_entry)?
          {
            CookieManager::import_cookies_into_profile(&profile, &profiles_dir, &cookies_json)
              .map_err(|e| std::io::Error::other(format!("Failed to restore cookies: {e}")))?;
          }
        }

        self.save_profile(&profile)?;
        Ok(())
      })();

      if let Err(e) = import_result {
        let _ = fs::remove_dir_all(&profile_uuid_dir);
        return Err(err_with(
          "PROFILE_IMPORT_FAILED",
          &[("detail", e.to_string())],
        ));
      }

      imported_profiles.push(profile);
    }

    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Warning: Failed to emit profiles-changed event: {e}");
    }

    Ok(ImportProfilesResult {
      imported_count: imported_profiles.len(),
      profile_names: imported_profiles
        .into_iter()
        .map(|profile| profile.name)
        .collect(),
    })
  }

  fn open_profile_export_archive(archive_path: &Path) -> Result<zip::ZipArchive<fs::File>, String> {
    if archive_path.as_os_str().is_empty() || !archive_path.is_file() {
      return Err(err_code("INVALID_IMPORT_ARCHIVE"));
    }

    let file = fs::File::open(archive_path).map_err(|e| {
      err_with(
        "PROFILE_IMPORT_FAILED",
        &[("detail", format!("Failed to open archive: {e}"))],
      )
    })?;
    zip::ZipArchive::new(file).map_err(|_| err_code("INVALID_IMPORT_ARCHIVE"))
  }

  fn validate_zip_entry_paths(archive: &mut zip::ZipArchive<fs::File>) -> Result<(), String> {
    for i in 0..archive.len() {
      let entry = archive
        .by_index(i)
        .map_err(|_| err_code("INVALID_IMPORT_ARCHIVE"))?;
      if entry.enclosed_name().is_none() {
        return Err(err_code("INVALID_IMPORT_ARCHIVE"));
      }
    }
    Ok(())
  }

  fn read_profile_export_manifest(
    archive: &mut zip::ZipArchive<fs::File>,
  ) -> Result<ExportProfilesManifest, String> {
    let manifest = Self::read_zip_text_entry(archive, "manifest.json")?;
    let manifest: ExportProfilesManifest =
      serde_json::from_str(&manifest).map_err(|_| err_code("INVALID_IMPORT_ARCHIVE"))?;
    if manifest.schema_version != 1 {
      return Err(err_code("INVALID_IMPORT_ARCHIVE"));
    }
    if manifest.profiles.is_empty() {
      return Err(err_code("PROFILE_IMPORT_EMPTY"));
    }
    Ok(manifest)
  }

  fn read_zip_text_entry(
    archive: &mut zip::ZipArchive<fs::File>,
    name: &str,
  ) -> Result<String, String> {
    let mut entry = archive
      .by_name(name)
      .map_err(|_| err_code("INVALID_IMPORT_ARCHIVE"))?;
    let mut contents = String::new();
    entry
      .read_to_string(&mut contents)
      .map_err(|_| err_code("INVALID_IMPORT_ARCHIVE"))?;
    Ok(contents)
  }

  fn read_zip_text_entry_optional(
    archive: &mut zip::ZipArchive<fs::File>,
    name: &str,
  ) -> Result<Option<String>, String> {
    match archive.by_name(name) {
      Ok(mut entry) => {
        let mut contents = String::new();
        entry
          .read_to_string(&mut contents)
          .map_err(|_| err_code("INVALID_IMPORT_ARCHIVE"))?;
        Ok(Some(contents))
      }
      Err(zip::result::ZipError::FileNotFound) => Ok(None),
      Err(_) => Err(err_code("INVALID_IMPORT_ARCHIVE")),
    }
  }

  fn extract_profile_data_from_zip(
    archive: &mut zip::ZipArchive<fs::File>,
    archive_prefix: &str,
    destination_dir: &Path,
  ) -> Result<(), Box<dyn std::error::Error>> {
    create_dir_all(destination_dir)?;
    let archive_prefix_path = Path::new(archive_prefix);

    for i in 0..archive.len() {
      let mut entry = archive.by_index(i)?;
      let entry_name = entry.name().to_string();
      if !entry_name.starts_with(archive_prefix) {
        continue;
      }

      let enclosed = entry
        .enclosed_name()
        .ok_or_else(|| format!("ZIP contains an invalid entry path: {}", entry.name()))?;
      let relative_path = match enclosed.strip_prefix(archive_prefix_path) {
        Ok(path) if !path.as_os_str().is_empty() => path,
        _ => continue,
      };
      let destination_path = destination_dir.join(relative_path);

      if entry.is_dir() {
        create_dir_all(&destination_path)?;
      } else {
        if let Some(parent) = destination_path.parent() {
          create_dir_all(parent)?;
        }
        let mut outfile = fs::File::create(&destination_path)?;
        std::io::copy(&mut entry, &mut outfile)?;
      }
    }

    Ok(())
  }

  fn profile_name_set<'a>(names: impl Iterator<Item = &'a str>) -> HashSet<String> {
    names.map(|name| name.to_lowercase()).collect()
  }

  fn unique_import_profile_name(
    original_name: &str,
    used_names: &mut HashSet<String>,
  ) -> (String, bool) {
    let base_name = if original_name.trim().is_empty() {
      "Imported Profile"
    } else {
      original_name.trim()
    };
    if used_names.insert(base_name.to_lowercase()) {
      return (base_name.to_string(), false);
    }

    let first_candidate = format!("{base_name} (Imported)");
    if used_names.insert(first_candidate.to_lowercase()) {
      return (first_candidate, true);
    }

    for index in 2.. {
      let candidate = format!("{base_name} (Imported {index})");
      if used_names.insert(candidate.to_lowercase()) {
        return (candidate, true);
      }
    }

    unreachable!()
  }

  fn clear_invalid_profile_references(
    profile: &mut BrowserProfile,
    valid_proxy_ids: &HashSet<String>,
    valid_vpn_ids: &HashSet<String>,
    valid_group_ids: &HashSet<String>,
    valid_extension_group_ids: &HashSet<String>,
  ) {
    if !profile
      .proxy_id
      .as_ref()
      .is_some_and(|id| valid_proxy_ids.contains(id))
    {
      profile.proxy_id = None;
    }
    if !profile
      .vpn_id
      .as_ref()
      .is_some_and(|id| valid_vpn_ids.contains(id))
    {
      profile.vpn_id = None;
    }
    if !profile
      .group_id
      .as_ref()
      .is_some_and(|id| valid_group_ids.contains(id))
    {
      profile.group_id = None;
    }
    if !profile
      .extension_group_id
      .as_ref()
      .is_some_and(|id| valid_extension_group_ids.contains(id))
    {
      profile.extension_group_id = None;
    }
  }

  fn add_directory_to_zip<W: Write + std::io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    root: &Path,
    current: &Path,
    archive_prefix: &str,
    options: zip::write::FileOptions<'_, ()>,
  ) -> Result<(), Box<dyn std::error::Error>> {
    for entry in fs::read_dir(current)? {
      let entry = entry?;
      let source_path = entry.path();
      let metadata = fs::symlink_metadata(&source_path)?;
      if metadata.file_type().is_symlink() {
        continue;
      }

      let relative_path = source_path.strip_prefix(root)?;
      let archive_path = format!(
        "{}/{}",
        archive_prefix,
        relative_path.to_string_lossy().replace('\\', "/")
      );

      if metadata.is_dir() {
        zip.add_directory(format!("{archive_path}/"), options)?;
        Self::add_directory_to_zip(zip, root, &source_path, archive_prefix, options)?;
      } else if metadata.is_file() {
        zip.start_file(archive_path, options)?;
        let bytes = fs::read(&source_path)?;
        zip.write_all(&bytes)?;
      }
    }

    Ok(())
  }

  pub fn rename_profile(
    &self,
    _app_handle: &tauri::AppHandle,
    profile_id: &str,
    new_name: &str,
  ) -> Result<BrowserProfile, Box<dyn std::error::Error>> {
    // Check if new name already exists (case insensitive)
    let existing_profiles = self.list_profiles()?;
    if existing_profiles
      .iter()
      .any(|p| p.name.to_lowercase() == new_name.to_lowercase())
    {
      return Err(format!("Profile with name '{new_name}' already exists").into());
    }

    // Find the profile by ID
    let profile_uuid =
      uuid::Uuid::parse_str(profile_id).map_err(|_| format!("Invalid profile ID: {profile_id}"))?;
    let mut profile = existing_profiles
      .into_iter()
      .find(|p| p.id == profile_uuid)
      .ok_or_else(|| format!("Profile with ID '{profile_id}' not found"))?;

    // Update profile name (no need to move directories since we use UUID)
    profile.name = new_name.to_string();

    // Save profile with new name
    self.save_profile(&profile)?;

    crate::sync::queue_profile_sync_if_eligible(&profile);

    // Keep tag suggestions up to date after name change (rebuild from all profiles)
    let _ = crate::tag_manager::TAG_MANAGER.lock().map(|tm| {
      let _ = tm.rebuild_from_profiles(&self.list_profiles().unwrap_or_default());
    });

    // Emit profile rename event
    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Warning: Failed to emit profiles-changed event: {e}");
    }

    Ok(profile)
  }

  pub fn delete_profile(
    &self,
    app_handle: &tauri::AppHandle,
    profile_id: &str,
  ) -> Result<(), Box<dyn std::error::Error>> {
    log::info!("Attempting to delete profile with ID: {profile_id}");

    // Find the profile by ID
    let profile_uuid =
      uuid::Uuid::parse_str(profile_id).map_err(|_| format!("Invalid profile ID: {profile_id}"))?;
    let profiles = self.list_profiles()?;
    let profile = profiles
      .into_iter()
      .find(|p| p.id == profile_uuid)
      .ok_or_else(|| format!("Profile with ID '{profile_id}' not found"))?;

    // Check if browser is running (cross-OS profiles can't be running locally)
    if profile.process_id.is_some() && !profile.is_cross_os() {
      return Err(
        "Cannot delete profile while browser is running. Please stop the browser first.".into(),
      );
    }

    // Remember sync mode before deleting local files
    let was_sync_enabled = profile.is_sync_enabled();

    let profiles_dir = self.get_profiles_dir();
    let profile_uuid_dir = profiles_dir.join(profile.id.to_string());

    // Delete the entire UUID directory (contains both metadata.json and profile data)
    if profile_uuid_dir.exists() {
      log::info!("Deleting profile directory: {}", profile_uuid_dir.display());
      fs::remove_dir_all(&profile_uuid_dir)?;
      log::info!("Profile directory deleted successfully");
    }

    // Verify deletion was successful
    if profile_uuid_dir.exists() {
      return Err(format!("Failed to completely delete profile '{}'", profile.name).into());
    }

    log::info!(
      "Profile '{}' (ID: {}) deleted successfully",
      profile.name,
      profile_id
    );

    // If sync was enabled, also delete from S3
    if was_sync_enabled {
      let profile_id_owned = profile_id.to_string();
      let app_handle_clone = app_handle.clone();
      tauri::async_runtime::spawn(async move {
        match crate::sync::SyncEngine::create_from_settings(&app_handle_clone).await {
          Ok(engine) => {
            if let Err(e) = engine.delete_profile(&profile_id_owned).await {
              log::warn!(
                "Failed to delete profile {} from sync: {}",
                profile_id_owned,
                e
              );
            } else {
              log::info!("Profile {} deleted from S3 sync storage", profile_id_owned);
            }
          }
          Err(e) => {
            log::debug!("Sync not configured, skipping remote deletion: {}", e);
          }
        }
      });
    }

    // Rebuild tag suggestions after deletion
    let _ = crate::tag_manager::TAG_MANAGER.lock().map(|tm| {
      let _ = tm.rebuild_from_profiles(&self.list_profiles().unwrap_or_default());
    });

    // Always perform cleanup after profile deletion to remove unused binaries
    if let Err(e) = DownloadedBrowsersRegistry::instance().cleanup_unused_binaries() {
      log::warn!("Warning: Failed to cleanup unused binaries after profile deletion: {e}");
    }

    // Emit profile deletion event
    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Warning: Failed to emit profiles-changed event: {e}");
    }

    Ok(())
  }

  /// Delete a profile from the local filesystem only, without triggering remote sync deletion.
  /// Used when a profile was deleted on another device and the local copy should be cleaned up.
  pub fn delete_profile_local_only(
    &self,
    profile_id: &str,
  ) -> Result<(), Box<dyn std::error::Error>> {
    let profiles_dir = self.get_profiles_dir();
    let profile_dir = profiles_dir.join(profile_id);
    if profile_dir.exists() {
      fs::remove_dir_all(&profile_dir)?;
      log::info!("Deleted local profile {} (tombstoned remotely)", profile_id);
    }

    if let Err(e) = crate::downloaded_browsers_registry::DownloadedBrowsersRegistry::instance()
      .cleanup_unused_binaries()
    {
      log::warn!("Failed to cleanup binaries after tombstone deletion: {e}");
    }

    let _ = crate::events::emit_empty("profiles-changed");
    Ok(())
  }

  pub fn update_profile_version(
    &self,
    _app_handle: &tauri::AppHandle,
    profile_id: &str,
    version: &str,
  ) -> Result<BrowserProfile, Box<dyn std::error::Error>> {
    // Find the profile by ID
    let profile_uuid =
      uuid::Uuid::parse_str(profile_id).map_err(|_| format!("Invalid profile ID: {profile_id}"))?;
    let profiles = self.list_profiles()?;
    let mut profile = profiles
      .into_iter()
      .find(|p| p.id == profile_uuid)
      .ok_or_else(|| format!("Profile with ID '{profile_id}' not found"))?;

    // Check if the browser is currently running
    if profile.process_id.is_some() {
      return Err(
        "Cannot update version while browser is running. Please stop the browser first.".into(),
      );
    }

    // Verify the new version is downloaded
    let browser_type = BrowserType::from_str(&profile.browser)
      .map_err(|_| format!("Invalid browser type: {}", profile.browser))?;
    let browser = create_browser(browser_type.clone());
    let binaries_dir = self.get_binaries_dir();

    if !browser.is_version_downloaded(version, &binaries_dir) {
      return Err(format!("Browser version {version} is not downloaded").into());
    }

    // Update version
    profile.version = version.to_string();

    // Update the release_type based on the version and browser
    profile.release_type = if is_browser_version_nightly(&profile.browser, version, None) {
      "nightly".to_string()
    } else {
      "stable".to_string()
    };

    // Save the updated profile
    self.save_profile(&profile)?;

    // Emit profile update event
    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Warning: Failed to emit profiles-changed event: {e}");
    }

    Ok(profile)
  }

  pub fn assign_profiles_to_group(
    &self,
    _app_handle: &tauri::AppHandle,
    profile_ids: Vec<String>,
    group_id: Option<String>,
  ) -> Result<(), Box<dyn std::error::Error>> {
    let profiles = self.list_profiles()?;

    for profile_id in profile_ids {
      let profile_uuid = uuid::Uuid::parse_str(&profile_id)
        .map_err(|_| format!("Invalid profile ID: {profile_id}"))?;
      let mut profile = profiles
        .iter()
        .find(|p| p.id == profile_uuid)
        .ok_or_else(|| format!("Profile with ID '{profile_id}' not found"))?
        .clone();

      // Check if browser is running
      if profile.process_id.is_some() {
        return Err(format!(
          "Cannot modify group for profile '{}' while browser is running. Please stop the browser first.", profile.name
        ).into());
      }

      profile.group_id = group_id.clone();
      self.save_profile(&profile)?;

      crate::sync::queue_profile_sync_if_eligible(&profile);

      // Auto-enable sync for new group if profile has sync enabled
      if profile.is_sync_enabled() {
        if let Some(ref new_group_id) = group_id {
          let group_id_clone = new_group_id.clone();
          tauri::async_runtime::spawn(async move {
            let _ = crate::sync::enable_group_sync_if_needed(&group_id_clone).await;
            if let Some(scheduler) = crate::sync::get_global_scheduler() {
              scheduler.queue_group_sync(group_id_clone).await;
            }
          });
        }
      }
    }

    // Rebuild tag suggestions after group changes just in case
    let _ = crate::tag_manager::TAG_MANAGER.lock().map(|tm| {
      let _ = tm.rebuild_from_profiles(&self.list_profiles().unwrap_or_default());
    });

    // Emit profile group assignment event
    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Warning: Failed to emit profiles-changed event: {e}");
    }

    Ok(())
  }

  pub fn update_profile_tags(
    &self,
    _app_handle: &tauri::AppHandle,
    profile_id: &str,
    tags: Vec<String>,
  ) -> Result<BrowserProfile, Box<dyn std::error::Error>> {
    // Find the profile by ID
    let profile_uuid =
      uuid::Uuid::parse_str(profile_id).map_err(|_| format!("Invalid profile ID: {profile_id}"))?;
    let profiles = self.list_profiles()?;
    let mut profile = profiles
      .into_iter()
      .find(|p| p.id == profile_uuid)
      .ok_or_else(|| format!("Profile with ID '{profile_id}' not found"))?;

    let mut seen = std::collections::HashSet::new();
    let mut deduped: Vec<String> = Vec::with_capacity(tags.len());
    for t in tags.into_iter() {
      if seen.insert(t.clone()) {
        deduped.push(t);
      }
    }
    profile.tags = deduped;

    // Save profile
    self.save_profile(&profile)?;

    crate::sync::queue_profile_sync_if_eligible(&profile);

    // Update global tag suggestions from all profiles
    let _ = crate::tag_manager::TAG_MANAGER.lock().map(|tm| {
      let _ = tm.rebuild_from_profiles(&self.list_profiles().unwrap_or_default());
    });

    // Emit profile tags update event
    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Warning: Failed to emit profiles-changed event: {e}");
    }

    Ok(profile)
  }

  pub fn update_profile_note(
    &self,
    _app_handle: &tauri::AppHandle,
    profile_id: &str,
    note: Option<String>,
  ) -> Result<BrowserProfile, Box<dyn std::error::Error>> {
    // Find the profile by ID
    let profile_uuid =
      uuid::Uuid::parse_str(profile_id).map_err(|_| format!("Invalid profile ID: {profile_id}"))?;
    let profiles = self.list_profiles()?;
    let mut profile = profiles
      .into_iter()
      .find(|p| p.id == profile_uuid)
      .ok_or_else(|| format!("Profile with ID '{profile_id}' not found"))?;

    // Update note (trim whitespace, set to None if empty)
    profile.note = note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());

    // Save profile
    self.save_profile(&profile)?;

    crate::sync::queue_profile_sync_if_eligible(&profile);

    // Emit profile note update event
    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Warning: Failed to emit profiles-changed event: {e}");
    }

    Ok(profile)
  }

  pub fn update_profile_launch_hook(
    &self,
    _app_handle: &tauri::AppHandle,
    profile_id: &str,
    launch_hook: Option<String>,
  ) -> Result<BrowserProfile, Box<dyn std::error::Error>> {
    let profile_uuid =
      uuid::Uuid::parse_str(profile_id).map_err(|_| format!("Invalid profile ID: {profile_id}"))?;
    let profiles = self.list_profiles()?;
    let mut profile = profiles
      .into_iter()
      .find(|p| p.id == profile_uuid)
      .ok_or_else(|| format!("Profile with ID '{profile_id}' not found"))?;

    profile.launch_hook = Self::normalize_launch_hook(launch_hook)?;

    self.save_profile(&profile)?;

    crate::sync::queue_profile_sync_if_eligible(&profile);

    if let Err(e) = events::emit("profile-updated", &profile) {
      log::warn!("Warning: Failed to emit profile update event: {e}");
    }

    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Warning: Failed to emit profiles-changed event: {e}");
    }

    Ok(profile)
  }

  pub fn update_profile_proxy_bypass_rules(
    &self,
    _app_handle: &tauri::AppHandle,
    profile_id: &str,
    rules: Vec<String>,
  ) -> Result<BrowserProfile, Box<dyn std::error::Error>> {
    let profile_uuid =
      uuid::Uuid::parse_str(profile_id).map_err(|_| format!("Invalid profile ID: {profile_id}"))?;
    let profiles = self.list_profiles()?;
    let mut profile = profiles
      .into_iter()
      .find(|p| p.id == profile_uuid)
      .ok_or_else(|| format!("Profile with ID '{profile_id}' not found"))?;

    profile.proxy_bypass_rules = rules;

    self.save_profile(&profile)?;

    crate::sync::queue_profile_sync_if_eligible(&profile);

    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Warning: Failed to emit profiles-changed event: {e}");
    }

    Ok(profile)
  }

  pub fn update_profile_dns_blocklist(
    &self,
    profile_id: &str,
    dns_blocklist: Option<String>,
  ) -> Result<BrowserProfile, Box<dyn std::error::Error>> {
    let profile_uuid =
      uuid::Uuid::parse_str(profile_id).map_err(|_| format!("Invalid profile ID: {profile_id}"))?;
    let profiles = self.list_profiles()?;
    let mut profile = profiles
      .into_iter()
      .find(|p| p.id == profile_uuid)
      .ok_or_else(|| format!("Profile with ID '{profile_id}' not found"))?;

    profile.dns_blocklist = dns_blocklist;

    self.save_profile(&profile)?;

    crate::sync::queue_profile_sync_if_eligible(&profile);

    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Warning: Failed to emit profiles-changed event: {e}");
    }

    Ok(profile)
  }

  pub fn delete_multiple_profiles(
    &self,
    app_handle: &tauri::AppHandle,
    profile_ids: Vec<String>,
  ) -> Result<(), Box<dyn std::error::Error>> {
    let profiles = self.list_profiles()?;
    let mut sync_enabled_ids: Vec<String> = Vec::new();

    for profile_id in profile_ids {
      let profile_uuid = uuid::Uuid::parse_str(&profile_id)
        .map_err(|_| format!("Invalid profile ID: {profile_id}"))?;
      let profile = profiles
        .iter()
        .find(|p| p.id == profile_uuid)
        .ok_or_else(|| format!("Profile with ID '{profile_id}' not found"))?;

      // Check if browser is running (cross-OS profiles can't be running locally)
      if profile.process_id.is_some() && !profile.is_cross_os() {
        return Err(
          format!(
            "Cannot delete profile '{}' while browser is running. Please stop the browser first.",
            profile.name
          )
          .into(),
        );
      }

      // Track sync-enabled profiles for remote deletion
      if profile.is_sync_enabled() {
        sync_enabled_ids.push(profile_id.clone());
      }

      // Delete the profile
      let profiles_dir = self.get_profiles_dir();
      let profile_uuid_dir = profiles_dir.join(profile.id.to_string());

      if profile_uuid_dir.exists() {
        std::fs::remove_dir_all(&profile_uuid_dir)?;
      }
    }

    // Delete sync-enabled profiles from S3
    if !sync_enabled_ids.is_empty() {
      let app_handle_clone = app_handle.clone();
      tauri::async_runtime::spawn(async move {
        if let Ok(engine) = crate::sync::SyncEngine::create_from_settings(&app_handle_clone).await {
          for profile_id in sync_enabled_ids {
            if let Err(e) = engine.delete_profile(&profile_id).await {
              log::warn!("Failed to delete profile {} from sync: {}", profile_id, e);
            }
          }
        }
      });
    }

    // Emit profile deletion event
    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Warning: Failed to emit profiles-changed event: {e}");
    }

    Ok(())
  }

  fn generate_clone_name(&self, original_name: &str) -> Result<String, Box<dyn std::error::Error>> {
    let profiles = self.list_profiles()?;
    let existing_names: std::collections::HashSet<String> =
      profiles.iter().map(|p| p.name.clone()).collect();

    let candidate = format!("{original_name} (Copy)");
    if !existing_names.contains(&candidate) {
      return Ok(candidate);
    }

    for i in 2.. {
      let candidate = format!("{original_name} (Copy {i})");
      if !existing_names.contains(&candidate) {
        return Ok(candidate);
      }
    }

    unreachable!()
  }

  pub fn clone_profile(
    &self,
    profile_id: &str,
    custom_name: Option<String>,
  ) -> Result<BrowserProfile, Box<dyn std::error::Error>> {
    let profile_uuid =
      uuid::Uuid::parse_str(profile_id).map_err(|_| format!("Invalid profile ID: {profile_id}"))?;
    let profiles = self.list_profiles()?;
    let source = profiles
      .into_iter()
      .find(|p| p.id == profile_uuid)
      .ok_or_else(|| format!("Profile with ID '{profile_id}' not found"))?;

    if source.process_id.is_some() {
      return Err(
        "Cannot clone profile while browser is running. Please stop the browser first.".into(),
      );
    }

    let new_id = uuid::Uuid::new_v4();
    let clone_name = match custom_name {
      Some(name) if !name.trim().is_empty() => name.trim().to_string(),
      _ => self.generate_clone_name(&source.name)?,
    };

    let profiles_dir = self.get_profiles_dir();
    let source_dir = profiles_dir.join(source.id.to_string());
    let dest_dir = profiles_dir.join(new_id.to_string());

    if source_dir.exists() {
      crate::profile_importer::ProfileImporter::copy_directory_recursive(&source_dir, &dest_dir)?;
    } else {
      fs::create_dir_all(&dest_dir)?;
    }

    let new_profile = BrowserProfile {
      id: new_id,
      name: clone_name,
      browser: source.browser,
      version: source.version,
      proxy_id: source.proxy_id,
      vpn_id: source.vpn_id,
      launch_hook: source.launch_hook,
      process_id: None,
      last_launch: None,
      release_type: source.release_type,
      camoufox_config: source.camoufox_config,
      wayfern_config: source.wayfern_config,
      group_id: source.group_id,
      tags: source.tags,
      note: source.note,
      sync_mode: SyncMode::Disabled,
      encryption_salt: None,
      last_sync: None,
      host_os: Some(get_host_os()),
      ephemeral: false,
      extension_group_id: source.extension_group_id,
      proxy_bypass_rules: source.proxy_bypass_rules,
      created_by_id: None,
      created_by_email: None,
      dns_blocklist: source.dns_blocklist,
      password_protected: false,
      created_at: Some(
        std::time::SystemTime::now()
          .duration_since(std::time::UNIX_EPOCH)
          .map(|d| d.as_secs())
          .unwrap_or(0),
      ),
    };

    self.save_profile(&new_profile)?;

    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Warning: Failed to emit profiles-changed event: {e}");
    }

    Ok(new_profile)
  }

  pub async fn update_camoufox_config(
    &self,
    app_handle: tauri::AppHandle,
    profile_id: &str,
    config: CamoufoxConfig,
  ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Find the profile by ID
    let profile_uuid = uuid::Uuid::parse_str(profile_id).map_err(
      |_| -> Box<dyn std::error::Error + Send + Sync> {
        format!("Invalid profile ID: {profile_id}").into()
      },
    )?;
    let profiles =
      self
        .list_profiles()
        .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
          format!("Failed to list profiles: {e}").into()
        })?;
    let mut profile = profiles
      .into_iter()
      .find(|p| p.id == profile_uuid)
      .ok_or_else(|| -> Box<dyn std::error::Error + Send + Sync> {
        format!("Profile with ID '{profile_id}' not found").into()
      })?;

    // Check if the browser is currently running using the comprehensive status check
    let is_running = self
      .check_browser_status(app_handle.clone(), &profile)
      .await?;

    if is_running {
      return Err(
        "Cannot update Camoufox configuration while browser is running. Please stop the browser first.".into(),
      );
    }

    // Update the Camoufox configuration
    profile.camoufox_config = Some(config);

    // Save the updated profile
    self
      .save_profile(&profile)
      .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
        format!("Failed to save profile: {e}").into()
      })?;

    crate::sync::queue_profile_sync_if_eligible(&profile);

    log::info!(
      "Camoufox configuration updated for profile '{}' (ID: {}).",
      profile.name,
      profile_id
    );

    // Emit profile config update event
    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Warning: Failed to emit profiles-changed event: {e}");
    }

    Ok(())
  }

  pub async fn update_wayfern_config(
    &self,
    app_handle: tauri::AppHandle,
    profile_id: &str,
    config: WayfernConfig,
  ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Find the profile by ID
    let profile_uuid = uuid::Uuid::parse_str(profile_id).map_err(
      |_| -> Box<dyn std::error::Error + Send + Sync> {
        format!("Invalid profile ID: {profile_id}").into()
      },
    )?;
    let profiles =
      self
        .list_profiles()
        .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
          format!("Failed to list profiles: {e}").into()
        })?;
    let mut profile = profiles
      .into_iter()
      .find(|p| p.id == profile_uuid)
      .ok_or_else(|| -> Box<dyn std::error::Error + Send + Sync> {
        format!("Profile with ID '{profile_id}' not found").into()
      })?;

    // Check if the browser is currently running using the comprehensive status check
    let is_running = self
      .check_browser_status(app_handle.clone(), &profile)
      .await?;

    if is_running {
      return Err(
        "Cannot update Wayfern configuration while browser is running. Please stop the browser first.".into(),
      );
    }

    // Update the Wayfern configuration
    profile.wayfern_config = Some(config);

    // Save the updated profile
    self
      .save_profile(&profile)
      .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
        format!("Failed to save profile: {e}").into()
      })?;

    crate::sync::queue_profile_sync_if_eligible(&profile);

    log::info!(
      "Wayfern configuration updated for profile '{}' (ID: {}).",
      profile.name,
      profile_id
    );

    // Emit profile config update event
    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Warning: Failed to emit profiles-changed event: {e}");
    }

    Ok(())
  }

  pub async fn update_profile_proxy(
    &self,
    _app_handle: tauri::AppHandle,
    profile_id: &str,
    proxy_id: Option<String>,
  ) -> Result<BrowserProfile, Box<dyn std::error::Error + Send + Sync>> {
    // Find the profile by ID
    let profile_uuid = uuid::Uuid::parse_str(profile_id).map_err(
      |_| -> Box<dyn std::error::Error + Send + Sync> {
        format!("Invalid profile ID: {profile_id}").into()
      },
    )?;
    let profiles =
      self
        .list_profiles()
        .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
          format!("Failed to list profiles: {e}").into()
        })?;

    let mut profile = profiles
      .into_iter()
      .find(|p| p.id == profile_uuid)
      .ok_or_else(|| -> Box<dyn std::error::Error + Send + Sync> {
        format!("Profile with ID '{profile_id}' not found").into()
      })?;

    // Remember old proxy_id for cleanup (not used yet, but may be needed for cleanup)
    let _old_proxy_id = profile.proxy_id.clone();

    // Update proxy settings and clear VPN (mutual exclusion)
    profile.proxy_id = proxy_id.clone();
    profile.vpn_id = None;

    // Save the updated profile
    self
      .save_profile(&profile)
      .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
        format!("Failed to save profile: {e}").into()
      })?;

    crate::sync::queue_profile_sync_if_eligible(&profile);

    // Auto-enable sync for new proxy if profile has sync enabled
    if profile.is_sync_enabled() {
      if let Some(ref new_proxy_id) = proxy_id {
        let _ = crate::sync::enable_proxy_sync_if_needed(new_proxy_id).await;
        if let Some(scheduler) = crate::sync::get_global_scheduler() {
          scheduler.queue_proxy_sync(new_proxy_id.clone()).await;
        }
      }
    }

    // Update on-disk browser profile config immediately
    if let Some(proxy_id_ref) = &proxy_id {
      if let Some(proxy_settings) = PROXY_MANAGER.get_proxy_settings_by_id(proxy_id_ref) {
        let profiles_dir = self.get_profiles_dir();
        let profile_path = profiles_dir.join(profile.id.to_string()).join("profile");
        self
          .apply_proxy_settings_to_profile(&profile_path, &proxy_settings, None)
          .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
            format!("Failed to apply proxy settings: {e}").into()
          })?;
      } else {
        // Proxy ID provided but proxy not found, disable proxy
        let profiles_dir = self.get_profiles_dir();
        let profile_path = profiles_dir.join(profile.id.to_string()).join("profile");
        self
          .disable_proxy_settings_in_profile(&profile_path)
          .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
            format!("Failed to disable proxy settings: {e}").into()
          })?;
      }
    } else {
      // No proxy ID provided, disable proxy
      let profiles_dir = self.get_profiles_dir();
      let profile_path = profiles_dir.join(profile.id.to_string()).join("profile");
      self
        .disable_proxy_settings_in_profile(&profile_path)
        .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
          format!("Failed to disable proxy settings: {e}").into()
        })?;
    }

    // Emit profile update event so frontend UIs can refresh immediately (e.g. proxy manager)
    if let Err(e) = events::emit("profile-updated", &profile) {
      log::warn!("Warning: Failed to emit profile update event: {e}");
    }

    // Emit general profiles changed event for profile list updates
    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Warning: Failed to emit profiles-changed event: {e}");
    }

    Ok(profile)
  }

  pub async fn update_profile_vpn(
    &self,
    _app_handle: tauri::AppHandle,
    profile_id: &str,
    vpn_id: Option<String>,
  ) -> Result<BrowserProfile, Box<dyn std::error::Error + Send + Sync>> {
    let profile_uuid = uuid::Uuid::parse_str(profile_id).map_err(
      |_| -> Box<dyn std::error::Error + Send + Sync> {
        format!("Invalid profile ID: {profile_id}").into()
      },
    )?;
    let profiles =
      self
        .list_profiles()
        .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
          format!("Failed to list profiles: {e}").into()
        })?;

    let mut profile = profiles
      .into_iter()
      .find(|p| p.id == profile_uuid)
      .ok_or_else(|| -> Box<dyn std::error::Error + Send + Sync> {
        format!("Profile with ID '{profile_id}' not found").into()
      })?;

    // Update VPN and clear proxy (mutual exclusion)
    profile.vpn_id = vpn_id.clone();
    profile.proxy_id = None;

    self
      .save_profile(&profile)
      .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
        format!("Failed to save profile: {e}").into()
      })?;

    crate::sync::queue_profile_sync_if_eligible(&profile);

    // Auto-enable sync for the new VPN if profile has sync enabled.
    if profile.is_sync_enabled() {
      if let Some(ref new_vpn_id) = vpn_id {
        let _ = crate::sync::enable_vpn_sync_if_needed(new_vpn_id).await;
        if let Some(scheduler) = crate::sync::get_global_scheduler() {
          scheduler.queue_vpn_sync(new_vpn_id.clone()).await;
        }
      }
    }

    if let Err(e) = events::emit("profile-updated", &profile) {
      log::warn!("Warning: Failed to emit profile update event: {e}");
    }

    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Warning: Failed to emit profiles-changed event: {e}");
    }

    Ok(profile)
  }

  pub fn update_profile_extension_group(
    &self,
    profile_id: &str,
    extension_group_id: Option<String>,
  ) -> Result<BrowserProfile, Box<dyn std::error::Error>> {
    let profile_uuid =
      uuid::Uuid::parse_str(profile_id).map_err(|_| format!("Invalid profile ID: {profile_id}"))?;
    let profiles = self.list_profiles()?;
    let mut profile = profiles
      .into_iter()
      .find(|p| p.id == profile_uuid)
      .ok_or_else(|| format!("Profile with ID '{profile_id}' not found"))?;

    profile.extension_group_id = extension_group_id.clone();
    self.save_profile(&profile)?;

    crate::sync::queue_profile_sync_if_eligible(&profile);

    // Auto-enable sync for the new extension group if profile has sync
    // enabled. The helper is sync internally; we fire-and-forget through
    // the async runtime so any I/O doesn't block this caller.
    if profile.is_sync_enabled() {
      if let Some(new_group_id) = extension_group_id {
        tauri::async_runtime::spawn(async move {
          let _ = crate::sync::enable_extension_group_sync_if_needed(&new_group_id).await;
          if let Some(scheduler) = crate::sync::get_global_scheduler() {
            scheduler.queue_extension_group_sync(new_group_id).await;
          }
        });
      }
    }

    if let Err(e) = events::emit("profile-updated", &profile) {
      log::warn!("Failed to emit profile update event: {e}");
    }
    if let Err(e) = events::emit_empty("profiles-changed") {
      log::warn!("Failed to emit profiles-changed event: {e}");
    }

    Ok(profile)
  }

  pub async fn check_browser_status(
    &self,
    app_handle: tauri::AppHandle,
    profile: &BrowserProfile,
  ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    // Handle Camoufox profiles using CamoufoxManager-based status checking
    if profile.browser == "camoufox" {
      return self.check_camoufox_status(&app_handle, profile).await;
    }

    // Handle Wayfern profiles using WayfernManager-based status checking
    if profile.browser == "wayfern" {
      return self.check_wayfern_status(&app_handle, profile).await;
    }

    // For non-camoufox browsers, use the existing PID-based logic
    let inner_profile = profile.clone();
    let system = System::new_with_specifics(
      RefreshKind::nothing().with_processes(ProcessRefreshKind::everything()),
    );
    let mut is_running = false;
    let mut found_pid: Option<u32> = None;

    // First check if the stored PID is still valid
    if let Some(pid) = profile.process_id {
      if let Some(process) = system.process(Pid::from(pid as usize)) {
        let cmd = process.cmd();
        // Verify this process is actually our browser with the correct profile
        let profiles_dir = self.get_profiles_dir();
        let profile_data_path = profile.get_profile_data_path(&profiles_dir);
        let profile_data_path_str = profile_data_path.to_string_lossy();
        let profile_path_match = cmd.iter().any(|s| {
          let arg = s.to_str().unwrap_or("");
          // For Firefox-based browsers, check for exact profile path match
          if profile.browser == "camoufox" {
            arg == profile_data_path_str
              || arg == format!("-profile={profile_data_path_str}")
              || (arg == "-profile"
                && cmd
                  .iter()
                  .any(|s2| s2.to_str().unwrap_or("") == profile_data_path_str))
          } else {
            // For Chromium-based browsers (Wayfern), check for user-data-dir
            arg.contains(&format!("--user-data-dir={profile_data_path_str}"))
              || arg == profile_data_path_str
          }
        });

        if profile_path_match {
          is_running = true;
          found_pid = Some(pid);
        }
      }
    }

    // If we didn't find the browser with the stored PID, search all processes
    if !is_running {
      for (pid, process) in system.processes() {
        let cmd = process.cmd();
        if cmd.len() >= 2 {
          // Check if this is the right browser executable first
          let exe_name = process.name().to_string_lossy().to_lowercase();
          let is_correct_browser = match profile.browser.as_str() {
            "camoufox" => exe_name.contains("camoufox") || exe_name.contains("firefox"),
            "wayfern" => {
              exe_name.contains("wayfern")
                || exe_name.contains("chromium")
                || exe_name.contains("chrome")
            }
            _ => false,
          };

          if !is_correct_browser {
            continue;
          }

          // Check for profile path match
          let profiles_dir = self.get_profiles_dir();
          let profile_data_path = profile.get_profile_data_path(&profiles_dir);
          let profile_data_path_str = profile_data_path.to_string_lossy();
          let profile_path_match = cmd.iter().any(|s| {
            let arg = s.to_str().unwrap_or("");
            // For Firefox-based browsers, check for exact profile path match
            if profile.browser == "camoufox" {
              arg == profile_data_path_str
                || arg == format!("-profile={profile_data_path_str}")
                || (arg == "-profile"
                  && cmd
                    .iter()
                    .any(|s2| s2.to_str().unwrap_or("") == profile_data_path_str))
            } else {
              // For Chromium-based browsers (Wayfern), check for user-data-dir
              arg.contains(&format!("--user-data-dir={profile_data_path_str}"))
                || arg == profile_data_path_str
            }
          });

          if profile_path_match {
            // Found a matching process
            found_pid = Some(pid.as_u32());
            is_running = true;
            log::info!(
              "Found browser process with PID: {} for profile: {}",
              pid.as_u32(),
              profile.name
            );
            break;
          }
        }
      }
    }

    // Only persist status changes if the profile metadata still exists on disk
    let profiles_dir = self.get_profiles_dir();
    let profile_uuid_dir = profiles_dir.join(profile.id.to_string());
    let metadata_file = profile_uuid_dir.join("metadata.json");
    let metadata_exists = metadata_file.exists();

    if metadata_exists {
      // Load the latest profile from disk to avoid overwriting fields like proxy_id
      let latest_profile: BrowserProfile = match std::fs::read_to_string(&metadata_file)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
      {
        Some(p) => p,
        None => inner_profile.clone(),
      };

      let mut merged = latest_profile.clone();
      let mut detected_stop = false;

      if let Some(pid) = found_pid {
        if merged.process_id != Some(pid) {
          let old_pid = merged.process_id;
          merged.process_id = Some(pid);
          if let Err(e) = self.save_profile(&merged) {
            log::warn!("Warning: Failed to update profile with new PID: {e}");
          }
          if let Some(prev) = old_pid {
            let _ = crate::proxy_manager::PROXY_MANAGER.update_proxy_pid(prev, pid);
          }
        }
      } else if merged.process_id.is_some() {
        // Clear the PID if no process found
        merged.process_id = None;
        if let Err(e) = self.save_profile(&merged) {
          log::warn!("Warning: Failed to clear profile PID: {e}");
        }
        detected_stop = true;
      }

      if detected_stop {
        if let Some(updated) = crate::auto_updater::AutoUpdater::instance()
          .update_profile_to_latest_installed(&app_handle, &merged)
        {
          merged = updated;
        }
      }

      // Emit profile update event to frontend
      if let Err(e) = events::emit("profile-updated", &merged) {
        log::warn!("Warning: Failed to emit profile update event: {e}");
      }
    }

    Ok(is_running)
  }

  // Check Camoufox status using CamoufoxManager
  async fn check_camoufox_status(
    &self,
    app_handle: &tauri::AppHandle,
    profile: &BrowserProfile,
  ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    let launcher = self.camoufox_manager;
    let profiles_dir = self.get_profiles_dir();
    let profile_data_path =
      crate::ephemeral_dirs::get_effective_profile_path(profile, &profiles_dir);
    let profile_path_str = profile_data_path.to_string_lossy();

    let is_open = match launcher.is_profile_open(&profile_path_str).await {
      Ok(is_open) => is_open,
      Err(e) => {
        log::warn!(
          "Warning: Failed to inspect Camoufox page targets for profile {}: {e}",
          profile.name
        );
        profile.process_id.is_some()
      }
    };

    let running_instance = if is_open {
      match launcher.find_camoufox_by_profile(&profile_path_str).await {
        Ok(Some(camoufox_process)) => Some(camoufox_process),
        Ok(None) => {
          log::warn!(
            "Camoufox browser is open for profile {} but the instance could not be resolved",
            profile.name
          );
          None
        }
        Err(e) => {
          log::warn!(
            "Warning: Failed to resolve Camoufox instance for profile {}: {e}",
            profile.name
          );
          None
        }
      }
    } else {
      None
    };

    let profiles_dir = self.get_profiles_dir();
    let profile_uuid_dir = profiles_dir.join(profile.id.to_string());
    let metadata_file = profile_uuid_dir.join("metadata.json");
    let metadata_exists = metadata_file.exists();

    if metadata_exists {
      let mut latest: BrowserProfile = match std::fs::read_to_string(&metadata_file)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
      {
        Some(p) => p,
        None => profile.clone(),
      };

      if let Some(camoufox_process) = running_instance {
        if latest.process_id != camoufox_process.processId {
          let old_pid = latest.process_id;
          latest.process_id = camoufox_process.processId;
          if let Err(e) = self.save_profile(&latest) {
            log::warn!("Warning: Failed to update Camoufox profile with process info: {e}");
          }
          if let (Some(prev), Some(new)) = (old_pid, camoufox_process.processId) {
            let _ = crate::proxy_manager::PROXY_MANAGER.update_proxy_pid(prev, new);
          }

          if let Err(e) = events::emit("profile-updated", &latest) {
            log::warn!("Warning: Failed to emit profile update event: {e}");
          }

          log::info!(
            "Camoufox browser is open for profile '{}' with PID: {:?}",
            profile.name,
            camoufox_process.processId
          );
        }
      } else if latest.process_id.is_some() {
        latest.process_id = None;
        if let Err(e) = self.save_profile(&latest) {
          log::warn!("Warning: Failed to clear Camoufox profile process info: {e}");
        }

        if profile.ephemeral {
          crate::ephemeral_dirs::remove_ephemeral_dir(&profile.id.to_string());
        }

        if let Some(updated) = crate::auto_updater::AutoUpdater::instance()
          .update_profile_to_latest_installed(app_handle, &latest)
        {
          latest = updated;
        }

        if let Err(e) = events::emit("profile-updated", &latest) {
          log::warn!("Warning: Failed to emit profile update event: {e}");
        }
      }
    }

    Ok(is_open)
  }

  // Check Wayfern status using WayfernManager
  async fn check_wayfern_status(
    &self,
    app_handle: &tauri::AppHandle,
    profile: &BrowserProfile,
  ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    let manager = self.wayfern_manager;
    let profiles_dir = self.get_profiles_dir();
    let profile_data_path =
      crate::ephemeral_dirs::get_effective_profile_path(profile, &profiles_dir);
    let profile_path_str = profile_data_path.to_string_lossy();

    let is_open = match manager.is_profile_open(&profile_path_str).await {
      Ok(is_open) => is_open,
      Err(e) => {
        log::warn!(
          "Warning: Failed to inspect Wayfern page targets for profile {}: {e}",
          profile.name
        );
        profile.process_id.is_some()
      }
    };

    let running_instance = if is_open {
      match manager.find_wayfern_by_profile(&profile_path_str).await {
        Some(wayfern_process) => Some(wayfern_process),
        None => {
          log::warn!(
            "Wayfern browser is open for profile {} but the instance could not be resolved",
            profile.name
          );
          None
        }
      }
    } else {
      None
    };

    let profiles_dir = self.get_profiles_dir();
    let profile_uuid_dir = profiles_dir.join(profile.id.to_string());
    let metadata_file = profile_uuid_dir.join("metadata.json");
    let metadata_exists = metadata_file.exists();

    if metadata_exists {
      let mut latest: BrowserProfile = match std::fs::read_to_string(&metadata_file)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
      {
        Some(p) => p,
        None => profile.clone(),
      };

      if let Some(wayfern_process) = running_instance {
        if latest.process_id != wayfern_process.processId {
          let old_pid = latest.process_id;
          latest.process_id = wayfern_process.processId;
          if let Err(e) = self.save_profile(&latest) {
            log::warn!("Warning: Failed to update Wayfern profile with process info: {e}");
          }
          if let (Some(prev), Some(new)) = (old_pid, wayfern_process.processId) {
            let _ = crate::proxy_manager::PROXY_MANAGER.update_proxy_pid(prev, new);
          }

          if let Err(e) = events::emit("profile-updated", &latest) {
            log::warn!("Warning: Failed to emit profile update event: {e}");
          }

          log::info!(
            "Wayfern browser is open for profile '{}' with PID: {:?}",
            profile.name,
            wayfern_process.processId
          );
        }
      } else if latest.process_id.is_some() {
        latest.process_id = None;
        if let Err(e) = self.save_profile(&latest) {
          log::warn!("Warning: Failed to clear Wayfern profile process info: {e}");
        }

        if profile.ephemeral {
          crate::ephemeral_dirs::remove_ephemeral_dir(&profile.id.to_string());
        }

        if let Some(updated) = crate::auto_updater::AutoUpdater::instance()
          .update_profile_to_latest_installed(app_handle, &latest)
        {
          latest = updated;
        }

        if let Err(e) = events::emit("profile-updated", &latest) {
          log::warn!("Warning: Failed to emit profile update event: {e}");
        }
      }
    }

    Ok(is_open)
  }

  fn get_common_firefox_preferences(&self) -> Vec<String> {
    vec![
      // Disable default browser check
      "user_pref(\"browser.shell.checkDefaultBrowser\", false);".to_string(),
      "user_pref(\"browser.shell.skipDefaultBrowserCheckOnFirstRun\", true);".to_string(),
      "user_pref(\"browser.preferences.moreFromMozilla\", false);".to_string(),
      "user_pref(\"services.sync.prefs.sync.browser.startup.upgradeDialog.enabled\", false);"
        .to_string(),
      // Disable welcome / first-run screens
      "user_pref(\"browser.aboutwelcome.enabled\", false);".to_string(),
      "user_pref(\"browser.startup.homepage_override.mstone\", \"ignore\");".to_string(),
      "user_pref(\"startup.homepage_welcome_url\", \"\");".to_string(),
      "user_pref(\"startup.homepage_welcome_url.additional\", \"\");".to_string(),
      "user_pref(\"startup.homepage_override_url\", \"\");".to_string(),
      // Keep extension updates enabled and allow sideloaded extensions.
      // - autoDisableScopes=0: profile-installed extensions are enabled by default.
      // - startupScanScopes=1: rescan SCOPE_PROFILE on each launch so freshly
      //   dropped .xpi files in <profile>/extensions/ get registered.
      // - signatures.required=false: accept unsigned/dev .xpi files. Camoufox
      //   is built without MOZ_REQUIRE_SIGNING so this is honored.
      "user_pref(\"extensions.update.enabled\", true);".to_string(),
      "user_pref(\"extensions.update.autoUpdateDefault\", true);".to_string(),
      "user_pref(\"extensions.autoDisableScopes\", 0);".to_string(),
      "user_pref(\"extensions.startupScanScopes\", 1);".to_string(),
      "user_pref(\"xpinstall.signatures.required\", false);".to_string(),
      // Completely disable browser update checking
      "user_pref(\"app.update.enabled\", false);".to_string(),
      "user_pref(\"app.update.auto\", false);".to_string(),
      "user_pref(\"app.update.mode\", 0);".to_string(),
      "user_pref(\"app.update.service.enabled\", false);".to_string(),
      "user_pref(\"app.update.staging.enabled\", false);".to_string(),
      "user_pref(\"app.update.silent\", true);".to_string(),
      "user_pref(\"app.update.disabledForTesting\", true);".to_string(),
      // Prevent update URL access entirely
      "user_pref(\"app.update.url\", \"\");".to_string(),
      "user_pref(\"app.update.url.manual\", \"\");".to_string(),
      "user_pref(\"app.update.url.details\", \"\");".to_string(),
      // Disable update timing/scheduling
      "user_pref(\"app.update.timerFirstInterval\", 999999999);".to_string(),
      "user_pref(\"app.update.interval\", 999999999);".to_string(),
      "user_pref(\"app.update.background.interval\", 999999999);".to_string(),
      "user_pref(\"app.update.idletime\", 999999999);".to_string(),
      "user_pref(\"app.update.promptWaitTime\", 999999999);".to_string(),
      // Disable update attempts
      "user_pref(\"app.update.download.maxAttempts\", 0);".to_string(),
      "user_pref(\"app.update.elevate.maxAttempts\", 0);".to_string(),
      "user_pref(\"app.update.checkInstallTime\", false);".to_string(),
      // Suppress update UI/prompts/notifications
      "user_pref(\"app.update.doorhanger\", false);".to_string(),
      "user_pref(\"app.update.badge\", false);".to_string(),
      "user_pref(\"app.update.notifyDuringDownload\", false);".to_string(),
      "user_pref(\"app.update.background.scheduling.enabled\", false);".to_string(),
      "user_pref(\"app.update.background.enabled\", false);".to_string(),
      // Disable BITS (Windows Background Intelligent Transfer Service) updates
      "user_pref(\"app.update.BITS.enabled\", false);".to_string(),
      // Disable language pack updates
      "user_pref(\"app.update.langpack.enabled\", false);".to_string(),
      // Suppress upgrade dialogs on startup
      "user_pref(\"browser.startup.upgradeDialog.enabled\", false);".to_string(),
      // Disable update ping telemetry
      "user_pref(\"toolkit.telemetry.updatePing.enabled\", false);".to_string(),
      // Zen browser specific - disable welcome screen and updates
      "user_pref(\"zen.welcome-screen.seen\", true);".to_string(),
      "user_pref(\"zen.updates.enabled\", false);".to_string(),
      "user_pref(\"zen.updates.check-for-updates\", false);".to_string(),
      // Additional first-run suppressions
      "user_pref(\"app.normandy.first_run\", false);".to_string(),
      "user_pref(\"trailhead.firstrun.didSeeAboutWelcome\", true);".to_string(),
      "user_pref(\"datareporting.policy.dataSubmissionPolicyBypassNotification\", true);"
        .to_string(),
      "user_pref(\"toolkit.telemetry.reportingpolicy.firstRun\", false);".to_string(),
      // Disable quit confirmation dialogs
      "user_pref(\"browser.warnOnQuit\", false);".to_string(),
      "user_pref(\"browser.showQuitWarning\", false);".to_string(),
      "user_pref(\"browser.tabs.warnOnClose\", false);".to_string(),
      "user_pref(\"browser.tabs.warnOnCloseOtherTabs\", false);".to_string(),
      "user_pref(\"browser.sessionstore.warnOnQuit\", false);".to_string(),
    ]
  }

  pub fn apply_proxy_settings_to_profile(
    &self,
    profile_data_path: &Path,
    proxy: &ProxySettings,
    internal_proxy: Option<&ProxySettings>,
  ) -> Result<(), Box<dyn std::error::Error>> {
    let user_js_path = profile_data_path.join("user.js");
    let prefs_js_path = profile_data_path.join("prefs.js");

    // Remove prefs.js if it exists to ensure Firefox reads user.js instead
    // Firefox may cache proxy settings in prefs.js, so we need to clear it
    if prefs_js_path.exists() {
      log::info!("Removing prefs.js to ensure Firefox reads updated user.js settings");
      let _ = fs::remove_file(&prefs_js_path);
    }

    let mut preferences = Vec::new();

    // Add common Firefox preferences (like disabling default browser check)
    preferences.extend(self.get_common_firefox_preferences());

    // Determine which proxy settings to use
    let effective_proxy = internal_proxy.unwrap_or(proxy);
    let proxy_host = &effective_proxy.host;
    let proxy_port = effective_proxy.port;

    // Check if this is a SOCKS proxy (only possible when using upstream directly)
    let is_socks =
      internal_proxy.is_none() && (proxy.proxy_type == "socks4" || proxy.proxy_type == "socks5");

    log::info!(
      "Applying manual proxy settings to Firefox profile: {}:{} (is_internal: {}, is_socks: {})",
      proxy_host,
      proxy_port,
      internal_proxy.is_some(),
      is_socks
    );

    // Use MANUAL proxy configuration (type 1) instead of PAC file (type 2)
    // PAC files with file:// URLs are blocked by privacy-focused browsers like Zen
    // Manual proxy configuration works reliably across all Firefox variants
    preferences.push("user_pref(\"network.proxy.type\", 1);".to_string());

    if is_socks {
      // SOCKS proxy configuration
      preferences.extend([
        format!("user_pref(\"network.proxy.socks\", \"{}\");", proxy_host),
        format!("user_pref(\"network.proxy.socks_port\", {});", proxy_port),
        format!(
          "user_pref(\"network.proxy.socks_version\", {});",
          if proxy.proxy_type == "socks5" { 5 } else { 4 }
        ),
        "user_pref(\"network.proxy.http\", \"\");".to_string(),
        "user_pref(\"network.proxy.http_port\", 0);".to_string(),
        "user_pref(\"network.proxy.ssl\", \"\");".to_string(),
        "user_pref(\"network.proxy.ssl_port\", 0);".to_string(),
      ]);
    } else {
      // HTTP/HTTPS proxy configuration (including our internal local proxy)
      preferences.extend([
        format!("user_pref(\"network.proxy.http\", \"{}\");", proxy_host),
        format!("user_pref(\"network.proxy.http_port\", {});", proxy_port),
        format!("user_pref(\"network.proxy.ssl\", \"{}\");", proxy_host),
        format!("user_pref(\"network.proxy.ssl_port\", {});", proxy_port),
        format!("user_pref(\"network.proxy.ftp\", \"{}\");", proxy_host),
        format!("user_pref(\"network.proxy.ftp_port\", {});", proxy_port),
        "user_pref(\"network.proxy.socks\", \"\");".to_string(),
        "user_pref(\"network.proxy.socks_port\", 0);".to_string(),
      ]);
    }

    // Common proxy settings - keep it simple like proxy-chain expected
    preferences.extend([
      "user_pref(\"network.proxy.no_proxies_on\", \"\");".to_string(),
      "user_pref(\"network.proxy.autoconfig_url\", \"\");".to_string(),
      // Disable QUIC/HTTP3 - it bypasses HTTP proxy
      "user_pref(\"network.http.http3.enable\", false);".to_string(),
      "user_pref(\"network.http.http3.enabled\", false);".to_string(),
    ]);

    // Write settings to user.js file
    let user_js_content = preferences.join("\n");
    fs::write(user_js_path, &user_js_content)?;
    log::info!(
      "Updated user.js with manual proxy settings: {}:{}",
      proxy_host,
      proxy_port
    );

    Ok(())
  }

  pub fn disable_proxy_settings_in_profile(
    &self,
    profile_data_path: &Path,
  ) -> Result<(), Box<dyn std::error::Error>> {
    let user_js_path = profile_data_path.join("user.js");
    let mut preferences = Vec::new();

    // Get the UUID directory (parent of profile data directory)
    let uuid_dir = profile_data_path
      .parent()
      .ok_or("Invalid profile path - cannot find UUID directory")?;

    // Add common Firefox preferences (like disabling default browser check)
    preferences.extend(self.get_common_firefox_preferences());

    preferences.push("user_pref(\"network.proxy.type\", 0);".to_string());
    preferences.push("user_pref(\"network.proxy.failover_direct\", true);".to_string());

    // Create a direct proxy PAC file in UUID directory
    let pac_content = "function FindProxyForURL(url, host) { return 'DIRECT'; }";
    let pac_path = uuid_dir.join("proxy.pac");
    fs::write(&pac_path, pac_content)?;
    let pac_url =
      url::Url::from_file_path(&pac_path).map_err(|_| "Failed to convert PAC path to file URL")?;
    preferences.push(format!(
      "user_pref(\"network.proxy.autoconfig_url\", \"{}\");",
      pac_url.as_str()
    ));

    fs::write(user_js_path, preferences.join("\n"))?;

    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::cookie_manager::{CookieManager, UnifiedCookie};

  use rusqlite::{params, Connection};
  use std::io::Read;
  use std::sync::Mutex;
  use tempfile::TempDir;
  use zip::ZipArchive;

  static TEST_ENV_LOCK: Mutex<()> = Mutex::new(());

  fn create_test_profile_manager() -> (&'static ProfileManager, TempDir) {
    let temp_dir = TempDir::new().unwrap();

    // Mock the base directories by setting environment variables
    unsafe {
      std::env::set_var("HOME", temp_dir.path());
    }

    let profile_manager = ProfileManager::instance();
    let profiles_dir = profile_manager.get_profiles_dir();
    if profiles_dir.exists() {
      fs::remove_dir_all(&profiles_dir).expect("test profiles dir should be cleaned");
    }
    fs::create_dir_all(&profiles_dir).expect("test profiles dir should be created");
    (profile_manager, temp_dir)
  }

  fn create_saved_test_profile(manager: &ProfileManager, name: &str) -> BrowserProfile {
    let profile = BrowserProfile {
      id: uuid::Uuid::new_v4(),
      name: name.to_string(),
      browser: "camoufox".to_string(),
      version: "1.0.0".to_string(),
      release_type: "stable".to_string(),
      host_os: Some(get_host_os()),
      ..BrowserProfile::default()
    };
    manager.save_profile(&profile).expect("profile should save");
    profile
  }

  fn read_zip_entry(path: &Path, name: &str) -> String {
    let file = fs::File::open(path).expect("zip should open");
    let mut archive = ZipArchive::new(file).expect("zip should be readable");
    let mut entry = archive.by_name(name).expect("entry should exist");
    let mut contents = String::new();
    entry
      .read_to_string(&mut contents)
      .expect("entry should be utf8 text");
    contents
  }

  fn zip_entry_exists(path: &Path, name: &str) -> bool {
    let file = fs::File::open(path).expect("zip should open");
    let mut archive = ZipArchive::new(file).expect("zip should be readable");
    let exists = archive.by_name(name).is_ok();
    exists
  }

  fn write_profile_export_archive(
    path: &Path,
    profiles: Vec<(BrowserProfile, Vec<(&'static str, &'static str)>)>,
  ) {
    let file = fs::File::create(path).expect("archive should be created");
    let mut zip = zip::ZipWriter::new(file);
    let options =
      zip::write::FileOptions::<()>::default().compression_method(zip::CompressionMethod::Deflated);
    let manifest_profiles = profiles
      .iter()
      .map(|(profile, files)| ExportedProfileManifest {
        id: profile.id.to_string(),
        name: profile.name.clone(),
        browser: profile.browser.clone(),
        version: profile.version.clone(),
        has_profile_data: !files.is_empty(),
        password_protected: profile.password_protected,
        ephemeral: profile.ephemeral,
      })
      .collect();
    let manifest = ExportProfilesManifest {
      schema_version: 1,
      exported_at: 1,
      app_version: "test".to_string(),
      profiles: manifest_profiles,
    };

    zip
      .start_file("manifest.json", options)
      .expect("manifest should start");
    zip
      .write_all(
        serde_json::to_string_pretty(&manifest)
          .expect("manifest should serialize")
          .as_bytes(),
      )
      .expect("manifest should write");

    for (profile, files) in profiles {
      let root = format!("profiles/{}/", profile.id);
      zip
        .add_directory(&root, options)
        .expect("profile root should write");
      zip
        .start_file(format!("{root}metadata.json"), options)
        .expect("metadata should start");
      zip
        .write_all(
          serde_json::to_string_pretty(&profile)
            .expect("profile should serialize")
            .as_bytes(),
        )
        .expect("metadata should write");

      if !files.is_empty() {
        zip
          .add_directory(format!("{root}profile/"), options)
          .expect("profile data dir should write");
      }
      for (file_name, contents) in files {
        zip
          .start_file(format!("{root}profile/{file_name}"), options)
          .expect("profile data file should start");
        zip
          .write_all(contents.as_bytes())
          .expect("profile data should write");
      }
    }

    zip.finish().expect("archive should finish");
  }

  fn write_profile_export_archive_with_entries(
    path: &Path,
    profiles: Vec<(BrowserProfile, Vec<(&'static str, &'static str)>)>,
    extra_entries: Vec<(String, String)>,
  ) {
    let file = fs::File::create(path).expect("archive should be created");
    let mut zip = zip::ZipWriter::new(file);
    let options =
      zip::write::FileOptions::<()>::default().compression_method(zip::CompressionMethod::Deflated);
    let manifest_profiles = profiles
      .iter()
      .map(|(profile, files)| ExportedProfileManifest {
        id: profile.id.to_string(),
        name: profile.name.clone(),
        browser: profile.browser.clone(),
        version: profile.version.clone(),
        has_profile_data: !files.is_empty(),
        password_protected: profile.password_protected,
        ephemeral: profile.ephemeral,
      })
      .collect();
    let manifest = ExportProfilesManifest {
      schema_version: 1,
      exported_at: 1,
      app_version: "test".to_string(),
      profiles: manifest_profiles,
    };

    zip
      .start_file("manifest.json", options)
      .expect("manifest should start");
    zip
      .write_all(
        serde_json::to_string_pretty(&manifest)
          .expect("manifest should serialize")
          .as_bytes(),
      )
      .expect("manifest should write");

    for (profile, files) in profiles {
      let root = format!("profiles/{}/", profile.id);
      zip
        .add_directory(&root, options)
        .expect("profile root should write");
      zip
        .start_file(format!("{root}metadata.json"), options)
        .expect("metadata should start");
      zip
        .write_all(
          serde_json::to_string_pretty(&profile)
            .expect("profile should serialize")
            .as_bytes(),
        )
        .expect("metadata should write");

      if !files.is_empty() {
        zip
          .add_directory(format!("{root}profile/"), options)
          .expect("profile data dir should write");
      }
      for (file_name, contents) in files {
        zip
          .start_file(format!("{root}profile/{file_name}"), options)
          .expect("profile data file should start");
        zip
          .write_all(contents.as_bytes())
          .expect("profile data should write");
      }
    }

    for (entry_name, contents) in extra_entries {
      zip
        .start_file(entry_name, options)
        .expect("extra entry should start");
      zip
        .write_all(contents.as_bytes())
        .expect("extra entry should write");
    }

    zip.finish().expect("archive should finish");
  }

  fn test_export_profile(name: &str) -> BrowserProfile {
    BrowserProfile {
      id: uuid::Uuid::new_v4(),
      name: name.to_string(),
      browser: "camoufox".to_string(),
      version: "1.0.0".to_string(),
      release_type: "stable".to_string(),
      host_os: None,
      proxy_id: Some("missing-proxy".to_string()),
      vpn_id: Some("missing-vpn".to_string()),
      group_id: Some("missing-group".to_string()),
      extension_group_id: Some("missing-extension-group".to_string()),
      ..BrowserProfile::default()
    }
  }

  #[test]
  fn test_profile_manager_creation() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (_manager, _temp_dir) = create_test_profile_manager();
    // If we get here without panicking, the test passes
  }

  #[test]
  fn test_get_profiles_dir() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, _temp_dir) = create_test_profile_manager();
    let profiles_dir = manager.get_profiles_dir();

    assert!(
      profiles_dir.to_string_lossy().contains("DuduBrowser"),
      "Profiles dir should contain DuduBrowser"
    );
    assert!(
      profiles_dir.to_string_lossy().contains("profiles"),
      "Profiles dir should contain profiles"
    );
  }

  #[test]
  fn test_get_common_firefox_preferences() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, _temp_dir) = create_test_profile_manager();

    let prefs = manager.get_common_firefox_preferences();
    assert!(!prefs.is_empty(), "Should return non-empty preferences");

    // Check for some expected preferences
    let prefs_string = prefs.join("\n");
    assert!(
      prefs_string.contains("browser.shell.checkDefaultBrowser"),
      "Should contain default browser check preference"
    );
    assert!(
      prefs_string.contains("app.update.enabled"),
      "Should contain update preference"
    );
  }

  #[test]
  fn test_get_binaries_dir() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, _temp_dir) = create_test_profile_manager();

    let binaries_dir = manager.get_binaries_dir();
    let path_str = binaries_dir.to_string_lossy();

    assert!(
      path_str.contains("DuduBrowser"),
      "Binaries dir should contain DuduBrowser"
    );
    assert!(
      path_str.contains("binaries"),
      "Binaries dir should contain binaries"
    );
  }

  #[test]
  fn test_disable_proxy_settings_in_profile() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();

    // Create a test profile directory
    let profile_dir = temp_dir.path().join("test_profile");
    fs::create_dir_all(&profile_dir).expect("Should create profile directory");

    let result = manager.disable_proxy_settings_in_profile(&profile_dir);
    assert!(result.is_ok(), "Should successfully disable proxy settings");

    // Check that user.js was created
    let user_js_path = profile_dir.join("user.js");
    assert!(user_js_path.exists(), "user.js should be created");

    let content = fs::read_to_string(&user_js_path).expect("Should read user.js");
    assert!(
      content.contains("network.proxy.type"),
      "Should contain proxy type setting"
    );
    assert!(
      content.contains("0"),
      "Should set proxy type to 0 (no proxy)"
    );
  }

  #[test]
  fn test_apply_proxy_settings_to_profile() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();

    // Create a test profile directory structure
    let uuid_dir = temp_dir.path().join("test_uuid");
    let profile_dir = uuid_dir.join("profile");
    fs::create_dir_all(&profile_dir).expect("Should create profile directory");

    let proxy_settings = ProxySettings {
      proxy_type: "http".to_string(),
      host: "proxy.example.com".to_string(),
      port: 8080,
      username: Some("user".to_string()),
      password: Some("pass".to_string()),
    };

    let result = manager.apply_proxy_settings_to_profile(&profile_dir, &proxy_settings, None);
    assert!(result.is_ok(), "Should successfully apply proxy settings");

    // Check that user.js was created
    let user_js_path = profile_dir.join("user.js");
    assert!(user_js_path.exists(), "user.js should be created");

    let content = fs::read_to_string(&user_js_path).expect("Should read user.js");

    // Check for manual proxy configuration (type 1) instead of PAC (type 2)
    // Manual proxy is used because PAC file:// URLs are blocked by privacy browsers like Zen
    assert!(
      content.contains("network.proxy.type\", 1"),
      "Should set proxy type to 1 (manual)"
    );
    assert!(
      content.contains("network.proxy.http\", \"proxy.example.com\""),
      "Should set HTTP proxy host"
    );
    assert!(
      content.contains("network.proxy.http_port\", 8080"),
      "Should set HTTP proxy port"
    );
    assert!(
      content.contains("network.proxy.ssl\", \"proxy.example.com\""),
      "Should set SSL proxy host"
    );
    assert!(
      content.contains("network.proxy.ssl_port\", 8080"),
      "Should set SSL proxy port"
    );
  }

  #[test]
  fn test_pac_url_encodes_spaces_in_path() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();

    let uuid_dir = temp_dir.path().join("path with spaces");
    let profile_dir = uuid_dir.join("profile");
    fs::create_dir_all(&profile_dir).expect("Should create profile directory");

    let result = manager.disable_proxy_settings_in_profile(&profile_dir);
    assert!(result.is_ok(), "Should handle paths with spaces");

    let user_js = fs::read_to_string(profile_dir.join("user.js")).unwrap();
    let pac_line = user_js
      .lines()
      .find(|l| l.contains("autoconfig_url"))
      .expect("Should have autoconfig_url preference");

    assert!(
      !pac_line.contains("path with spaces"),
      "PAC URL should not contain raw spaces: {pac_line}"
    );
    assert!(
      pac_line.contains("path%20with%20spaces"),
      "PAC URL should percent-encode spaces: {pac_line}"
    );
  }

  #[test]
  fn test_normalize_launch_hook_accepts_http_and_https() {
    let http =
      ProfileManager::normalize_launch_hook(Some(" http://localhost:3000/hook ".to_string()))
        .unwrap();
    let https = ProfileManager::normalize_launch_hook(Some(
      "https://example.com/hooks/profile-launch".to_string(),
    ))
    .unwrap();

    assert_eq!(http.as_deref(), Some("http://localhost:3000/hook"));
    assert_eq!(
      https.as_deref(),
      Some("https://example.com/hooks/profile-launch")
    );
  }

  #[test]
  fn test_normalize_launch_hook_clears_empty_values() {
    let result = ProfileManager::normalize_launch_hook(Some("   ".to_string())).unwrap();
    assert!(result.is_none());
  }

  #[test]
  fn test_normalize_launch_hook_rejects_invalid_scheme() {
    let err = ProfileManager::normalize_launch_hook(Some("ftp://example.com/hook".to_string()))
      .unwrap_err();
    assert!(err.to_string().contains("http or https"));
  }

  #[test]
  fn test_validate_launch_hook_accepts_https_url() {
    let result = super::validate_launch_hook(Some("https://example.com/track")).unwrap();
    assert_eq!(result.as_deref(), Some("https://example.com/track"));
  }

  #[test]
  fn test_validate_launch_hook_rejects_garbage_with_code() {
    let err = super::validate_launch_hook(Some("not a url")).unwrap_err();
    let parsed: serde_json::Value = serde_json::from_str(&err).expect("error must be JSON");
    assert_eq!(parsed["code"], "INVALID_LAUNCH_HOOK_URL");
  }

  #[test]
  fn test_validate_launch_hook_rejects_non_http_scheme_with_code() {
    let err = super::validate_launch_hook(Some("ftp://example.com/hook")).unwrap_err();
    let parsed: serde_json::Value = serde_json::from_str(&err).expect("error must be JSON");
    assert_eq!(parsed["code"], "INVALID_LAUNCH_HOOK_URL");
  }

  #[test]
  fn test_validate_launch_hook_empty_clears_hook() {
    let result = super::validate_launch_hook(Some("")).unwrap();
    assert!(result.is_none());

    let result_ws = super::validate_launch_hook(Some("   ")).unwrap();
    assert!(result_ws.is_none());

    let result_none = super::validate_launch_hook(None).unwrap();
    assert!(result_none.is_none());
  }

  #[test]
  fn test_export_profiles_writes_metadata_and_profile_files() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();
    let profile = create_saved_test_profile(manager, "Export Me");
    let data_dir = profile.get_profile_data_path(&manager.get_profiles_dir());
    fs::create_dir_all(data_dir.join("nested")).expect("profile data dir should be created");
    fs::write(data_dir.join("nested/file.txt"), "profile data").expect("profile file should write");
    let cookie = UnifiedCookie {
      name: "sid".to_string(),
      value: "cookie-value".to_string(),
      domain: ".example.com".to_string(),
      path: "/".to_string(),
      expires: 1_700_000_000,
      is_secure: true,
      is_http_only: true,
      same_site: 1,
      creation_time: 1_700_000_000,
      last_accessed: 1_700_000_100,
    };
    let cookies_json = CookieManager::format_json_cookies(&[cookie]);
    CookieManager::import_cookies_into_profile(
      &profile,
      &manager.get_profiles_dir(),
      &cookies_json,
    )
    .expect("cookie import should seed the profile");

    let destination = temp_dir.path().join("profiles.zip");
    let result = manager
      .export_profiles(vec![profile.id.to_string()], destination.clone())
      .expect("export should succeed");

    assert_eq!(result.exported_count, 1);
    assert_eq!(result.profile_names, vec!["Export Me"]);
    assert!(destination.exists());

    let manifest = read_zip_entry(&destination, "manifest.json");
    assert!(manifest.contains("\"schema_version\": 1"));
    assert!(manifest.contains("\"Export Me\""));

    let exported_data = read_zip_entry(
      &destination,
      &format!("profiles/{}/profile/nested/file.txt", profile.id),
    );
    assert_eq!(exported_data, "profile data");

    let exported_cookies = read_zip_entry(
      &destination,
      &format!("profiles/{}/cookies.json", profile.id),
    );
    assert!(exported_cookies.contains("\"sid\""));
    assert!(exported_cookies.contains("cookie-value"));
  }

  #[cfg(target_os = "windows")]
  #[test]
  fn test_export_profiles_reads_wayfern_cookies_from_legacy_default_path() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();
    let profile = BrowserProfile {
      id: uuid::Uuid::new_v4(),
      name: "Legacy Cookies".to_string(),
      browser: "wayfern".to_string(),
      version: "1.0.0".to_string(),
      release_type: "stable".to_string(),
      host_os: Some(get_host_os()),
      ..BrowserProfile::default()
    };
    manager.save_profile(&profile).expect("profile should save");
    let cookie = UnifiedCookie {
      name: "legacy_sid".to_string(),
      value: "legacy-cookie-value".to_string(),
      domain: ".example.com".to_string(),
      path: "/".to_string(),
      expires: 1_700_000_000,
      is_secure: true,
      is_http_only: true,
      same_site: 1,
      creation_time: 1_700_000_000,
      last_accessed: 1_700_000_100,
    };
    let cookies_json = CookieManager::format_json_cookies(&[cookie]);
    CookieManager::import_cookies_into_profile(
      &profile,
      &manager.get_profiles_dir(),
      &cookies_json,
    )
    .expect("cookie import should seed the profile");

    let data_dir = profile.get_profile_data_path(&manager.get_profiles_dir());
    let network_cookie_db = data_dir.join("Default").join("Network").join("Cookies");
    let legacy_cookie_db = data_dir.join("Default").join("Cookies");
    fs::rename(&network_cookie_db, &legacy_cookie_db)
      .expect("cookie db should move to legacy Chromium location");

    let destination = temp_dir.path().join("legacy-cookies.zip");
    manager
      .export_profiles(vec![profile.id.to_string()], destination.clone())
      .expect("export should succeed");

    let exported_cookies = read_zip_entry(
      &destination,
      &format!("profiles/{}/cookies.json", profile.id),
    );
    assert!(exported_cookies.contains("\"legacy_sid\""));
    assert!(exported_cookies.contains("legacy-cookie-value"));
  }

  #[test]
  fn test_export_profiles_skips_cookies_json_when_wayfern_decryption_incomplete() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();
    let profile = BrowserProfile {
      id: uuid::Uuid::new_v4(),
      name: "Encrypted Wayfern".to_string(),
      browser: "wayfern".to_string(),
      version: "1.0.0".to_string(),
      release_type: "stable".to_string(),
      host_os: Some(get_host_os()),
      ..BrowserProfile::default()
    };
    manager.save_profile(&profile).expect("profile should save");

    let cookie = UnifiedCookie {
      name: "sid".to_string(),
      value: "cookie-value".to_string(),
      domain: ".example.com".to_string(),
      path: "/".to_string(),
      expires: 1_700_000_000,
      is_secure: true,
      is_http_only: true,
      same_site: 1,
      creation_time: 1_700_000_000,
      last_accessed: 1_700_000_100,
    };
    let cookies_json = CookieManager::format_json_cookies(&[cookie]);
    CookieManager::import_cookies_into_profile(
      &profile,
      &manager.get_profiles_dir(),
      &cookies_json,
    )
    .expect("cookie import should seed the profile");

    let data_dir = profile.get_profile_data_path(&manager.get_profiles_dir());
    fs::write(
      data_dir.join("Local State"),
      r#"{"os_crypt":{"encrypted_key":"DPAPIencrypted-key"}}"#,
    )
    .expect("Windows Chromium Local State should write");
    let network_cookie_db = data_dir.join("Default").join("Network").join("Cookies");
    let cookie_db = if network_cookie_db.exists() {
      network_cookie_db
    } else {
      data_dir.join("Default").join("Cookies")
    };
    let conn = Connection::open(&cookie_db).expect("cookie db should open");
    conn
      .execute(
        "UPDATE cookies SET value = '', encrypted_value = ?1 WHERE name = 'sid'",
        params![b"v10not-decryptable".as_slice()],
      )
      .expect("cookie should be marked encrypted");

    let destination = temp_dir.path().join("profiles-incomplete-cookies.zip");
    manager
      .export_profiles(vec![profile.id.to_string()], destination.clone())
      .expect("export should still succeed");

    assert!(
      zip_entry_exists(
        &destination,
        &format!("profiles/{}/profile/Default/Cookies", profile.id),
      ) || zip_entry_exists(
        &destination,
        &format!("profiles/{}/profile/Default/Network/Cookies", profile.id),
      ),
      "raw cookie DB must remain in the profile archive"
    );
    assert!(
      zip_entry_exists(
        &destination,
        &format!("profiles/{}/profile/Local State", profile.id),
      ),
      "Windows Chromium Local State must remain with the raw cookie DB so encrypted cookies are restorable"
    );
    assert!(
      !zip_entry_exists(
        &destination,
        &format!("profiles/{}/cookies.json", profile.id),
      ),
      "normalized cookies.json must be omitted when encrypted cookies cannot be decrypted"
    );
  }

  #[test]
  fn test_export_profiles_supports_multiple_profiles() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();
    let first = create_saved_test_profile(manager, "First");
    let second = create_saved_test_profile(manager, "Second");

    let destination = temp_dir.path().join("multi.zip");
    let result = manager
      .export_profiles(
        vec![first.id.to_string(), second.id.to_string()],
        destination.clone(),
      )
      .expect("export should succeed");

    assert_eq!(result.exported_count, 2);
    let first_metadata = read_zip_entry(
      &destination,
      &format!("profiles/{}/metadata.json", first.id),
    );
    let second_metadata = read_zip_entry(
      &destination,
      &format!("profiles/{}/metadata.json", second.id),
    );
    assert!(first_metadata.contains("\"First\""));
    assert!(second_metadata.contains("\"Second\""));
  }

  #[test]
  fn test_export_profiles_supports_missing_profile_data_dir() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();
    let profile = create_saved_test_profile(manager, "Metadata Only");

    let destination = temp_dir.path().join("metadata-only.zip");
    manager
      .export_profiles(vec![profile.id.to_string()], destination.clone())
      .expect("export should succeed");

    let metadata = read_zip_entry(
      &destination,
      &format!("profiles/{}/metadata.json", profile.id),
    );
    assert!(metadata.contains("\"Metadata Only\""));
  }

  #[test]
  fn test_export_profiles_rejects_running_profile() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();
    let mut profile = create_saved_test_profile(manager, "Running");
    profile.process_id = Some(123);
    manager.save_profile(&profile).expect("profile should save");

    let destination = temp_dir.path().join("running.zip");
    let err = manager
      .export_profiles(vec![profile.id.to_string()], destination)
      .expect_err("running profile should be rejected");
    let parsed: serde_json::Value = serde_json::from_str(&err).expect("error must be JSON");
    assert_eq!(parsed["code"], "PROFILE_RUNNING");
  }

  #[test]
  fn test_export_profiles_rejects_invalid_profile_id() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();
    let destination = temp_dir.path().join("invalid.zip");
    let err = manager
      .export_profiles(vec!["not-a-uuid".to_string()], destination)
      .expect_err("invalid profile id should be rejected");
    let parsed: serde_json::Value = serde_json::from_str(&err).expect("error must be JSON");
    assert_eq!(parsed["code"], "INVALID_PROFILE_ID");
  }

  #[test]
  fn test_export_profiles_rejects_missing_profile_id() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();
    let destination = temp_dir.path().join("missing.zip");
    let err = manager
      .export_profiles(vec![uuid::Uuid::new_v4().to_string()], destination)
      .expect_err("missing profile should be rejected");
    let parsed: serde_json::Value = serde_json::from_str(&err).expect("error must be JSON");
    assert_eq!(parsed["code"], "PROFILE_NOT_FOUND");
  }

  #[test]
  fn test_inspect_profile_export_previews_auto_renamed_conflicts() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();
    create_saved_test_profile(manager, "Conflict");
    let archive_path = temp_dir.path().join("import.zip");
    write_profile_export_archive(
      &archive_path,
      vec![(test_export_profile("Conflict"), vec![])],
    );

    let preview = manager
      .inspect_profile_export(archive_path)
      .expect("preview should succeed");

    assert_eq!(preview.profiles.len(), 1);
    assert_eq!(preview.profiles[0].name, "Conflict");
    assert_eq!(preview.profiles[0].import_name, "Conflict (Imported)");
    assert!(preview.profiles[0].name_conflict);
  }

  #[test]
  fn test_import_profiles_restores_metadata_and_profile_files() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();
    let exported = test_export_profile("Imported");
    let old_id = exported.id;
    let archive_path = temp_dir.path().join("import.zip");
    write_profile_export_archive(
      &archive_path,
      vec![(exported, vec![("nested/file.txt", "profile data")])],
    );

    let result = manager
      .import_profiles(archive_path)
      .expect("import should succeed");

    assert_eq!(result.imported_count, 1);
    assert_eq!(result.profile_names, vec!["Imported"]);
    let profiles = manager.list_profiles().expect("profiles should list");
    let imported = profiles
      .iter()
      .find(|profile| profile.name == "Imported")
      .expect("imported profile should exist");
    assert_ne!(imported.id, old_id);
    assert!(imported.proxy_id.is_none());
    assert!(imported.vpn_id.is_none());
    assert!(imported.group_id.is_none());
    assert!(imported.extension_group_id.is_none());
    assert_eq!(imported.host_os, Some(get_host_os()));

    let imported_data = fs::read_to_string(
      imported
        .get_profile_data_path(&manager.get_profiles_dir())
        .join("nested/file.txt"),
    )
    .expect("profile data should be copied");
    assert_eq!(imported_data, "profile data");
  }

  #[test]
  fn test_import_profiles_restores_wayfern_history_and_cookies() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();
    let mut exported = test_export_profile("Portable");
    exported.browser = "wayfern".to_string();
    exported.host_os = Some("windows".to_string());
    let old_id = exported.id;

    let cookie = UnifiedCookie {
      name: "sid".to_string(),
      value: "cookie-value".to_string(),
      domain: ".example.com".to_string(),
      path: "/".to_string(),
      expires: 1_700_000_000,
      is_secure: true,
      is_http_only: true,
      same_site: 1,
      creation_time: 1_700_000_000,
      last_accessed: 1_700_000_100,
    };
    let cookies_json = CookieManager::format_json_cookies(&[cookie]);
    let archive_path = temp_dir.path().join("portable-wayfern.zip");
    write_profile_export_archive_with_entries(
      &archive_path,
      vec![(
        exported,
        vec![
          ("Default/History", "history data"),
          ("Default/Preferences", "{}"),
        ],
      )],
      vec![(format!("profiles/{old_id}/cookies.json"), cookies_json)],
    );

    let result = manager
      .import_profiles(archive_path)
      .expect("import should succeed");

    assert_eq!(result.imported_count, 1);
    let profiles = manager.list_profiles().expect("profiles should list");
    let imported = profiles
      .iter()
      .find(|profile| profile.name == "Portable")
      .expect("imported profile should exist");
    assert_eq!(imported.host_os, Some(get_host_os()));
    assert_eq!(
      fs::read_to_string(
        imported
          .get_profile_data_path(&manager.get_profiles_dir())
          .join("Default/History"),
      )
      .expect("history should be copied"),
      "history data"
    );

    let cookies = CookieManager::read_cookies(&imported.id.to_string())
      .expect("cookies should be readable after import");
    let imported_cookie = cookies
      .domains
      .iter()
      .flat_map(|d| d.cookies.iter())
      .find(|cookie| cookie.name == "sid")
      .expect("imported cookie should exist");
    assert_eq!(imported_cookie.value, "cookie-value");
  }

  #[test]
  fn test_import_profiles_restores_camoufox_cookies() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();
    let mut exported = test_export_profile("Portable Camoufox");
    exported.browser = "camoufox".to_string();
    exported.host_os = Some("windows".to_string());
    let old_id = exported.id;

    let cookie = UnifiedCookie {
      name: "sid".to_string(),
      value: "cookie-value".to_string(),
      domain: ".example.com".to_string(),
      path: "/".to_string(),
      expires: 1_700_000_000,
      is_secure: true,
      is_http_only: true,
      same_site: 1,
      creation_time: 1_700_000_000,
      last_accessed: 1_700_000_100,
    };
    let cookies_json = CookieManager::format_json_cookies(&[cookie]);
    let archive_path = temp_dir.path().join("portable-camoufox.zip");
    write_profile_export_archive_with_entries(
      &archive_path,
      vec![(exported, vec![])],
      vec![(format!("profiles/{old_id}/cookies.json"), cookies_json)],
    );

    let result = manager
      .import_profiles(archive_path)
      .expect("import should succeed");

    assert_eq!(result.imported_count, 1);
    let profiles = manager.list_profiles().expect("profiles should list");
    let imported = profiles
      .iter()
      .find(|profile| profile.name == "Portable Camoufox")
      .expect("imported profile should exist");

    let cookies = CookieManager::read_cookies(&imported.id.to_string())
      .expect("cookies should be readable after import");
    let imported_cookie = cookies
      .domains
      .iter()
      .flat_map(|d| d.cookies.iter())
      .find(|cookie| cookie.name == "sid")
      .expect("imported cookie should exist");
    assert_eq!(imported_cookie.value, "cookie-value");
  }

  #[test]
  fn test_import_profiles_auto_renames_duplicates() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();
    create_saved_test_profile(manager, "Duplicate");
    let archive_path = temp_dir.path().join("duplicates.zip");
    write_profile_export_archive(
      &archive_path,
      vec![
        (test_export_profile("Duplicate"), vec![]),
        (test_export_profile("Duplicate"), vec![]),
      ],
    );

    let result = manager
      .import_profiles(archive_path)
      .expect("import should succeed");

    assert_eq!(
      result.profile_names,
      vec!["Duplicate (Imported)", "Duplicate (Imported 2)"]
    );
  }

  #[test]
  fn test_import_profiles_rejects_missing_manifest() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();
    let archive_path = temp_dir.path().join("invalid.zip");
    {
      let file = fs::File::create(&archive_path).expect("archive should create");
      zip::ZipWriter::new(file)
        .finish()
        .expect("archive should finish");
    }

    let err = manager
      .inspect_profile_export(archive_path)
      .expect_err("invalid archive should be rejected");
    let parsed: serde_json::Value = serde_json::from_str(&err).expect("error must be JSON");
    assert_eq!(parsed["code"], "INVALID_IMPORT_ARCHIVE");
  }

  #[test]
  fn test_import_profiles_rejects_unsupported_schema() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();
    let archive_path = temp_dir.path().join("unsupported.zip");
    {
      let file = fs::File::create(&archive_path).expect("archive should create");
      let mut zip = zip::ZipWriter::new(file);
      let options = zip::write::FileOptions::<()>::default();
      zip
        .start_file("manifest.json", options)
        .expect("manifest should start");
      zip
        .write_all(br#"{"schema_version":99,"exported_at":1,"app_version":"test","profiles":[]}"#)
        .expect("manifest should write");
      zip.finish().expect("archive should finish");
    }

    let err = manager
      .inspect_profile_export(archive_path)
      .expect_err("unsupported archive should be rejected");
    let parsed: serde_json::Value = serde_json::from_str(&err).expect("error must be JSON");
    assert_eq!(parsed["code"], "INVALID_IMPORT_ARCHIVE");
  }

  #[test]
  fn test_import_profiles_rejects_zip_traversal_entries() {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let (manager, temp_dir) = create_test_profile_manager();
    let archive_path = temp_dir.path().join("traversal.zip");
    {
      let file = fs::File::create(&archive_path).expect("archive should create");
      let mut zip = zip::ZipWriter::new(file);
      let options = zip::write::FileOptions::<()>::default();
      zip
        .start_file("../outside.txt", options)
        .expect("entry should start");
      zip.write_all(b"bad").expect("entry should write");
      zip.finish().expect("archive should finish");
    }

    let err = manager
      .inspect_profile_export(archive_path)
      .expect_err("traversal archive should be rejected");
    let parsed: serde_json::Value = serde_json::from_str(&err).expect("error must be JSON");
    assert_eq!(parsed["code"], "INVALID_IMPORT_ARCHIVE");
  }
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn create_browser_profile_with_group(
  app_handle: tauri::AppHandle,
  name: String,
  browser: String,
  version: String,
  release_type: String,
  proxy_id: Option<String>,
  vpn_id: Option<String>,
  camoufox_config: Option<CamoufoxConfig>,
  wayfern_config: Option<WayfernConfig>,
  group_id: Option<String>,
  ephemeral: bool,
  dns_blocklist: Option<String>,
  launch_hook: Option<String>,
) -> Result<BrowserProfile, String> {
  let profile_manager = ProfileManager::instance();
  profile_manager
    .create_profile_with_group(
      &app_handle,
      &name,
      &browser,
      &version,
      &release_type,
      proxy_id,
      vpn_id,
      camoufox_config,
      wayfern_config,
      group_id,
      ephemeral,
      dns_blocklist,
      launch_hook,
    )
    .await
    .map_err(|e| format!("Failed to create profile: {e}"))
}

#[tauri::command]
pub fn list_browser_profiles() -> Result<Vec<BrowserProfile>, String> {
  let profile_manager = ProfileManager::instance();
  profile_manager
    .list_profiles()
    .map_err(|e| format!("Failed to list profiles: {e}"))
}

#[tauri::command]
pub fn export_profiles(
  profile_ids: Vec<String>,
  destination_path: String,
) -> Result<ExportProfilesResult, String> {
  ProfileManager::instance().export_profiles(profile_ids, PathBuf::from(destination_path))
}

#[tauri::command]
pub fn inspect_profile_export(archive_path: String) -> Result<ProfileExportPreview, String> {
  ProfileManager::instance().inspect_profile_export(PathBuf::from(archive_path))
}

#[tauri::command]
pub fn import_profiles(archive_path: String) -> Result<ImportProfilesResult, String> {
  ProfileManager::instance().import_profiles(PathBuf::from(archive_path))
}

#[tauri::command]
pub async fn update_profile_proxy(
  app_handle: tauri::AppHandle,
  profile_id: String,
  proxy_id: Option<String>,
) -> Result<BrowserProfile, String> {
  let profile_manager = ProfileManager::instance();
  profile_manager
    .update_profile_proxy(app_handle, &profile_id, proxy_id)
    .await
    .map_err(|e| format!("Failed to update profile: {e}"))
}

#[tauri::command]
pub async fn update_profile_vpn(
  app_handle: tauri::AppHandle,
  profile_id: String,
  vpn_id: Option<String>,
) -> Result<BrowserProfile, String> {
  let profile_manager = ProfileManager::instance();
  profile_manager
    .update_profile_vpn(app_handle, &profile_id, vpn_id)
    .await
    .map_err(|e| format!("Failed to update profile VPN: {e}"))
}

#[tauri::command]
pub fn update_profile_tags(
  app_handle: tauri::AppHandle,
  profile_id: String,
  tags: Vec<String>,
) -> Result<BrowserProfile, String> {
  let profile_manager = ProfileManager::instance();
  profile_manager
    .update_profile_tags(&app_handle, &profile_id, tags)
    .map_err(|e| format!("Failed to update profile tags: {e}"))
}

#[tauri::command]
pub fn update_profile_note(
  app_handle: tauri::AppHandle,
  profile_id: String,
  note: Option<String>,
) -> Result<BrowserProfile, String> {
  let profile_manager = ProfileManager::instance();
  profile_manager
    .update_profile_note(&app_handle, &profile_id, note)
    .map_err(|e| format!("Failed to update profile note: {e}"))
}

/// Validate a launch hook value. Returns `Ok(None)` for "clear the hook"
/// (`None`, empty, or whitespace-only), `Ok(Some(_))` for a valid http(s)
/// URL, or `Err` with the `INVALID_LAUNCH_HOOK_URL` code payload.
pub(crate) fn validate_launch_hook(launch_hook: Option<&str>) -> Result<Option<String>, String> {
  let Some(raw) = launch_hook else {
    return Ok(None);
  };
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return Ok(None);
  }
  let ok = url::Url::parse(trimmed)
    .ok()
    .map(|u| matches!(u.scheme(), "http" | "https"))
    .unwrap_or(false);
  if !ok {
    return Err(serde_json::json!({ "code": "INVALID_LAUNCH_HOOK_URL" }).to_string());
  }
  Ok(Some(trimmed.to_string()))
}

#[tauri::command]
pub fn update_profile_launch_hook(
  app_handle: tauri::AppHandle,
  profile_id: String,
  launch_hook: Option<String>,
) -> Result<BrowserProfile, String> {
  validate_launch_hook(launch_hook.as_deref())?;
  let profile_manager = ProfileManager::instance();
  profile_manager
    .update_profile_launch_hook(&app_handle, &profile_id, launch_hook)
    .map_err(|e| format!("Failed to update profile launch hook: {e}"))
}

#[tauri::command]
pub fn update_profile_proxy_bypass_rules(
  app_handle: tauri::AppHandle,
  profile_id: String,
  rules: Vec<String>,
) -> Result<BrowserProfile, String> {
  let profile_manager = ProfileManager::instance();
  profile_manager
    .update_profile_proxy_bypass_rules(&app_handle, &profile_id, rules)
    .map_err(|e| format!("Failed to update proxy bypass rules: {e}"))
}

#[tauri::command]
pub fn update_profile_dns_blocklist(
  profile_id: String,
  dns_blocklist: Option<String>,
) -> Result<BrowserProfile, String> {
  let profile_manager = ProfileManager::instance();
  profile_manager
    .update_profile_dns_blocklist(&profile_id, dns_blocklist)
    .map_err(|e| format!("Failed to update DNS blocklist: {e}"))
}

#[tauri::command]
pub async fn check_browser_status(
  app_handle: tauri::AppHandle,
  profile: BrowserProfile,
) -> Result<bool, String> {
  let profile_manager = ProfileManager::instance();
  profile_manager
    .check_browser_status(app_handle, &profile)
    .await
    .map_err(|e| format!("Failed to check browser status: {e}"))
}

#[tauri::command]
pub fn rename_profile(
  app_handle: tauri::AppHandle,
  profile_id: String,
  new_name: String,
) -> Result<BrowserProfile, String> {
  let profile_manager = ProfileManager::instance();
  profile_manager
    .rename_profile(&app_handle, &profile_id, &new_name)
    .map_err(|e| format!("Failed to rename profile: {e}"))
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn create_browser_profile_new(
  app_handle: tauri::AppHandle,
  name: String,
  browser_str: String,
  version: String,
  release_type: String,
  proxy_id: Option<String>,
  vpn_id: Option<String>,
  camoufox_config: Option<CamoufoxConfig>,
  wayfern_config: Option<WayfernConfig>,
  group_id: Option<String>,
  ephemeral: Option<bool>,
  dns_blocklist: Option<String>,
  launch_hook: Option<String>,
) -> Result<BrowserProfile, String> {
  let browser_type =
    BrowserType::from_str(&browser_str).map_err(|e| format!("Invalid browser type: {e}"))?;
  create_browser_profile_with_group(
    app_handle,
    name,
    browser_type.as_str().to_string(),
    version,
    release_type,
    proxy_id,
    vpn_id,
    camoufox_config,
    wayfern_config,
    group_id,
    ephemeral.unwrap_or(false),
    dns_blocklist,
    launch_hook,
  )
  .await
}

#[tauri::command]
pub async fn update_camoufox_config(
  app_handle: tauri::AppHandle,
  profile_id: String,
  config: CamoufoxConfig,
) -> Result<(), String> {
  let profile_manager = ProfileManager::instance();
  profile_manager
    .update_camoufox_config(app_handle, &profile_id, config)
    .await
    .map_err(|e| format!("Failed to update Camoufox config: {e}"))
}

#[tauri::command]
pub async fn update_wayfern_config(
  app_handle: tauri::AppHandle,
  profile_id: String,
  config: WayfernConfig,
) -> Result<(), String> {
  let profile_manager = ProfileManager::instance();
  profile_manager
    .update_wayfern_config(app_handle, &profile_id, config)
    .await
    .map_err(|e| format!("Failed to update Wayfern config: {e}"))
}

#[tauri::command]
pub fn clone_profile(profile_id: String, name: Option<String>) -> Result<BrowserProfile, String> {
  ProfileManager::instance()
    .clone_profile(&profile_id, name)
    .map_err(|e| format!("Failed to clone profile: {e}"))
}

#[tauri::command]
pub fn delete_profile(app_handle: tauri::AppHandle, profile_id: String) -> Result<(), String> {
  ProfileManager::instance()
    .delete_profile(&app_handle, &profile_id)
    .map_err(|e| format!("Failed to delete profile: {e}"))
}

lazy_static::lazy_static! {
  static ref PROFILE_MANAGER: ProfileManager = ProfileManager::new();
}
