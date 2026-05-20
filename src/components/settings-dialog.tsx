"use client";

import { invoke } from "@tauri-apps/api/core";
import { writeText as writeClipboardText } from "@tauri-apps/plugin-clipboard-manager";
import Color from "color";
import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { BsCamera, BsMic } from "react-icons/bs";
import { LuCloud, LuExternalLink, LuSettings, LuUser } from "react-icons/lu";
import { DnsBlocklistDialog } from "@/components/dns-blocklist-dialog";
import { LoadingButton } from "@/components/loading-button";
import { useTheme } from "@/components/theme-provider";
import {
  AnimatedTabs,
  AnimatedTabsContent,
  AnimatedTabsList,
  AnimatedTabsTrigger,
} from "@/components/ui/animated-tabs";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  ColorPicker,
  ColorPickerAlpha,
  ColorPickerEyeDropper,
  ColorPickerFormat,
  ColorPickerHue,
  ColorPickerOutput,
  ColorPickerSelection,
} from "@/components/ui/color-picker";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { useCloudAuth } from "@/hooks/use-cloud-auth";
import { useLanguage } from "@/hooks/use-language";
import type { PermissionType } from "@/hooks/use-permissions";
import { usePermissions } from "@/hooks/use-permissions";
import {
  getThemeByColors,
  getThemeById,
  THEME_VARIABLES,
  THEMES,
} from "@/lib/themes";
import { showErrorToast, showSuccessToast } from "@/lib/toast-utils";
import { cn } from "@/lib/utils";
import { RippleButton } from "./ui/ripple";

interface AppSettings {
  set_as_default_browser: boolean;
  theme: string;
  custom_theme?: Record<string, string>;
  api_enabled: boolean;
  api_port: number;
  api_token?: string;
  disable_auto_updates?: boolean;
  keep_decrypted_profiles_in_ram?: boolean;
  search_engine?: string;
}

interface CustomThemeState {
  selectedThemeId: string | null;
  colors: Record<string, string>;
}

interface PermissionInfo {
  permission_type: PermissionType;
  isGranted: boolean;
  description: string;
}

interface SettingsDialogProps {
  isOpen: boolean;
  onClose: () => void;
  onIntegrationsOpen?: () => void;
  onSyncOpen?: () => void;
  subPage?: boolean;
}

export function SettingsDialog({
  isOpen,
  onClose,
  onIntegrationsOpen,
  onSyncOpen,
  subPage,
}: SettingsDialogProps) {
  const [settings, setSettings] = useState<AppSettings>({
    set_as_default_browser: false,
    theme: "system",
    custom_theme: undefined,
    api_enabled: false,
    api_port: 10108,
    api_token: undefined,
    search_engine: "google",
  });
  const [originalSettings, setOriginalSettings] = useState<AppSettings>({
    set_as_default_browser: false,
    theme: "system",
    custom_theme: undefined,
    api_enabled: false,
    api_port: 10108,
    api_token: undefined,
    search_engine: "google",
  });
  const [customThemeState, setCustomThemeState] = useState<CustomThemeState>({
    selectedThemeId: null,
    colors: {},
  });
  const [isDefaultBrowser, setIsDefaultBrowser] = useState(false);
  const [isLoading, setIsLoading] = useState(false);
  const [isSaving, setIsSaving] = useState(false);
  const [isSettingDefault, setIsSettingDefault] = useState(false);
  const [isClearingCache, setIsClearingCache] = useState(false);
  const [permissions, setPermissions] = useState<PermissionInfo[]>([]);
  const [isLoadingPermissions, setIsLoadingPermissions] = useState(false);
  const [requestingPermission, setRequestingPermission] =
    useState<PermissionType | null>(null);
  const [isMacOS, setIsMacOS] = useState(false);
  const [dnsBlocklistDialogOpen, setDnsBlocklistDialogOpen] = useState(false);
  const [isLinux, setIsLinux] = useState(false);
  const [hasE2ePassword, setHasE2ePassword] = useState(false);
  const [e2ePassword, setE2ePassword] = useState("");
  const [e2ePasswordConfirm, setE2ePasswordConfirm] = useState("");
  const [e2eError, setE2eError] = useState("");
  const [isSavingE2e, setIsSavingE2e] = useState(false);
  const [isRemovingE2e, setIsRemovingE2e] = useState(false);
  const [isVerifyE2eOpen, setIsVerifyE2eOpen] = useState(false);
  const [verifyE2ePassword, setVerifyE2ePassword] = useState("");
  const [isVerifyingE2e, setIsVerifyingE2e] = useState(false);
  const [systemInfo, setSystemInfo] = useState<{
    app_version: string;
    os: string;
    arch: string;
    portable: boolean;
  } | null>(null);

  const { t } = useTranslation();
  const { setTheme } = useTheme();
  const {
    requestPermission,
    isMicrophoneAccessGranted,
    isCameraAccessGranted,
  } = usePermissions();
  const {
    currentLanguage,
    changeLanguage,
    supportedLanguages,
    isLoading: isLanguageLoading,
  } = useLanguage();
  const [selectedLanguage, setSelectedLanguage] = useState<string | null>(null);
  const [originalLanguage, setOriginalLanguage] = useState<string | null>(null);

  // Cloud auth for Account tab
  const { user, isLoggedIn, isLoading: isCloudLoading } = useCloudAuth();

  // Sync settings for Sync tab
  const [syncServerUrl, setSyncServerUrl] = useState("");
  const [syncToken, setSyncToken] = useState("");
  const [isTestingConnection, setIsTestingConnection] = useState(false);
  const [connectionStatus, setConnectionStatus] = useState<
    "unknown" | "testing" | "connected" | "error"
  >("unknown");
  const [isSavingSync, setIsSavingSync] = useState(false);

  const getPermissionIcon = useCallback((type: PermissionType) => {
    switch (type) {
      case "microphone":
        return <BsMic className="size-4" />;
      case "camera":
        return <BsCamera className="size-4" />;
    }
  }, []);

  const getPermissionDisplayName = useCallback(
    (type: PermissionType) => {
      switch (type) {
        case "microphone":
          return t("settings.permissions.microphone");
        case "camera":
          return t("settings.permissions.camera");
      }
    },
    [t],
  );

  const getStatusBadge = useCallback(
    (isGranted: boolean) => {
      if (isGranted) {
        return (
          <Badge
            variant="default"
            className="text-success-foreground bg-success"
          >
            {t("common.status.granted")}
          </Badge>
        );
      }
      return <Badge variant="secondary">{t("common.status.notGranted")}</Badge>;
    },
    [t],
  );

  const getPermissionDescription = useCallback(
    (type: PermissionType) => {
      switch (type) {
        case "microphone":
          return t("settings.permissions.microphoneDescription");
        case "camera":
          return t("settings.permissions.cameraDescription");
      }
    },
    [t],
  );

  const loadSettings = useCallback(async () => {
    setIsLoading(true);
    try {
      const appSettings = await invoke<AppSettings>("get_app_settings");
      const tokyoNightTheme = getThemeById("tokyo-night");
      if (!tokyoNightTheme) {
        throw new Error("Tokyo Night theme not found");
      }
      const merged: AppSettings = {
        ...appSettings,
        custom_theme:
          appSettings.custom_theme &&
          Object.keys(appSettings.custom_theme).length > 0
            ? appSettings.custom_theme
            : tokyoNightTheme.colors,
      };
      setSettings(merged);
      setOriginalSettings(merged);

      // Initialize custom theme state
      if (merged.theme === "custom" && merged.custom_theme) {
        const matchingTheme = getThemeByColors(merged.custom_theme);
        setCustomThemeState({
          selectedThemeId: matchingTheme?.id ?? null,
          colors: merged.custom_theme,
        });
      } else if (merged.theme === "custom") {
        setCustomThemeState({
          selectedThemeId: "tokyo-night",
          colors: tokyoNightTheme.colors,
        });
      }
      // Check E2E password status
      try {
        const hasPassword = await invoke<boolean>("check_has_e2e_password");
        setHasE2ePassword(hasPassword);
      } catch {
        setHasE2ePassword(false);
      }
      // Load system info
      try {
        const info = await invoke<{
          app_version: string;
          os: string;
          arch: string;
          portable: boolean;
        }>("get_system_info");
        setSystemInfo(info);
      } catch {
        setSystemInfo(null);
      }
    } catch (error) {
      console.error("Failed to load settings:", error);
    } finally {
      setIsLoading(false);
    }
  }, []);

  const loadSyncSettings = useCallback(async () => {
    try {
      const syncSettings = await invoke<{
        sync_server_url?: string;
        sync_token?: string;
      }>("get_sync_settings");
      setSyncServerUrl(syncSettings.sync_server_url ?? "");
      setSyncToken(syncSettings.sync_token ?? "");
    } catch (error) {
      console.error("Failed to load sync settings:", error);
    }
  }, []);

  const applyCustomTheme = useCallback((vars: Record<string, string>) => {
    const root = document.documentElement;
    Object.entries(vars).forEach(([k, v]) => {
      root.style.setProperty(k, v, "important");
    });
  }, []);

  const clearCustomTheme = useCallback(() => {
    const root = document.documentElement;
    THEME_VARIABLES.forEach(({ key }) => {
      root.style.removeProperty(key as string);
    });
  }, []);

  const loadPermissions = useCallback(() => {
    setIsLoadingPermissions(true);
    try {
      if (!isMacOS) {
        setPermissions([]);
        return;
      }

      const permissionList: PermissionInfo[] = [
        {
          permission_type: "microphone",
          isGranted: isMicrophoneAccessGranted,
          description: getPermissionDescription("microphone"),
        },
        {
          permission_type: "camera",
          isGranted: isCameraAccessGranted,
          description: getPermissionDescription("camera"),
        },
      ];

      setPermissions(permissionList);
    } catch (error) {
      console.error("Failed to load permissions:", error);
    } finally {
      setIsLoadingPermissions(false);
    }
  }, [
    getPermissionDescription,
    isCameraAccessGranted,
    isMacOS,
    isMicrophoneAccessGranted,
  ]);

  const checkDefaultBrowserStatus = useCallback(async () => {
    try {
      const isDefault = await invoke<boolean>("is_default_browser");
      setIsDefaultBrowser(isDefault);
    } catch (error) {
      console.error("Failed to check default browser status:", error);
    }
  }, []);

  const handleSetDefaultBrowser = useCallback(async () => {
    setIsSettingDefault(true);
    try {
      await invoke("set_as_default_browser");
      await checkDefaultBrowserStatus();
    } catch (error) {
      console.error("Failed to set as default browser:", error);
    } finally {
      setIsSettingDefault(false);
    }
  }, [checkDefaultBrowserStatus]);

  const handleClearCache = useCallback(async () => {
    setIsClearingCache(true);
    try {
      await invoke("clear_all_version_cache_and_refetch");
      await invoke("clear_all_traffic_stats");
    } catch (error) {
      console.error("Failed to clear cache:", error);
      showErrorToast(t("settings.advanced.clearCacheFailed"), {
        description:
          error instanceof Error ? error.message : t("common.errors.unknown"),
        duration: 4000,
      });
    } finally {
      setIsClearingCache(false);
    }
  }, [t]);

  const handleRequestPermission = useCallback(
    async (permissionType: PermissionType) => {
      setRequestingPermission(permissionType);
      try {
        await requestPermission(permissionType);
        showSuccessToast(
          t("settings.permissions.accessRequested", {
            permission: getPermissionDisplayName(permissionType),
          }),
        );
      } catch (error) {
        console.error("Failed to request permission:", error);
      } finally {
        setRequestingPermission(null);
      }
    },
    [getPermissionDisplayName, requestPermission, t],
  );

  const handleTestSyncConnection = useCallback(async () => {
    if (!syncServerUrl) {
      showErrorToast(t("sync.config.serverUrlRequired"));
      return;
    }
    setIsTestingConnection(true);
    setConnectionStatus("testing");
    try {
      const healthUrl = `${syncServerUrl.replace(/\/$/, "")}/health`;
      const response = await fetch(healthUrl);
      if (response.ok) {
        setConnectionStatus("connected");
        showSuccessToast(t("sync.config.connectionSuccess"));
      } else {
        setConnectionStatus("error");
        showErrorToast(t("sync.config.serverError"));
      }
    } catch {
      setConnectionStatus("error");
      showErrorToast(t("sync.config.connectFailed"));
    } finally {
      setIsTestingConnection(false);
    }
  }, [syncServerUrl, t]);

  const handleSaveSyncSettings = useCallback(async () => {
    setIsSavingSync(true);
    try {
      await invoke("save_sync_settings", {
        syncServerUrl: syncServerUrl || null,
        syncToken: syncToken || null,
      });
      try {
        await invoke("restart_sync_service");
      } catch (e) {
        console.error("Failed to restart sync service:", e);
      }
      showSuccessToast(t("sync.config.settingsSaved"));
    } catch (error) {
      console.error("Failed to save sync settings:", error);
      showErrorToast(String(error));
    } finally {
      setIsSavingSync(false);
    }
  }, [syncServerUrl, syncToken, t]);

  const handleSave = useCallback(async () => {
    setIsSaving(true);
    try {
      let settingsToSave: AppSettings = {
        ...settings,
        custom_theme:
          settings.theme === "custom"
            ? customThemeState.colors
            : settings.custom_theme,
      };

      const savedSettings = await invoke<AppSettings>("save_app_settings", {
        settings: settingsToSave,
      });

      setSettings(savedSettings);
      settingsToSave = savedSettings;
      setTheme(settings.theme);

      if (settings.theme === "custom") {
        if (Object.keys(customThemeState.colors).length > 0) {
          try {
            const root = document.documentElement;
            THEME_VARIABLES.forEach(({ key }) => {
              root.style.removeProperty(key as string);
            });
            Object.entries(customThemeState.colors).forEach(([k, v]) => {
              root.style.setProperty(k, v, "important");
            });
          } catch {
            /* empty */
          }
        }
      } else {
        try {
          const root = document.documentElement;
          THEME_VARIABLES.forEach(({ key }) => {
            root.style.removeProperty(key as string);
          });
        } catch {
          /* empty */
        }
      }

      if (selectedLanguage !== originalLanguage) {
        await changeLanguage(
          selectedLanguage === "system"
            ? null
            : (selectedLanguage as
                | "en"
                | "es"
                | "pt"
                | "fr"
                | "zh"
                | "ja"
                | "ru"),
        );
        setOriginalLanguage(selectedLanguage);
      }

      setOriginalSettings(settingsToSave);
      onClose();
    } catch (error) {
      console.error("Failed to save settings:", error);
    } finally {
      setIsSaving(false);
    }
  }, [
    onClose,
    setTheme,
    settings,
    customThemeState,
    selectedLanguage,
    originalLanguage,
    changeLanguage,
  ]);

  const updateSetting = useCallback(
    (
      key: keyof AppSettings,
      value: boolean | string | Record<string, string> | undefined,
    ) => {
      setSettings((prev) => ({ ...prev, [key]: value as unknown as never }));
    },
    [],
  );

  const handleClose = useCallback(() => {
    if (originalSettings.theme === "custom" && originalSettings.custom_theme) {
      applyCustomTheme(originalSettings.custom_theme);
    } else {
      clearCustomTheme();
    }

    if (originalSettings.theme === "custom" && originalSettings.custom_theme) {
      const matchingTheme = getThemeByColors(originalSettings.custom_theme);
      setCustomThemeState({
        selectedThemeId: matchingTheme?.id ?? null,
        colors: originalSettings.custom_theme,
      });
    }

    onClose();
  }, [
    originalSettings.theme,
    originalSettings.custom_theme,
    applyCustomTheme,
    clearCustomTheme,
    onClose,
  ]);

  useEffect(() => {
    if (settings.theme !== "custom") {
      clearCustomTheme();
    }
  }, [settings.theme, clearCustomTheme]);

  useEffect(() => {
    if (isOpen) {
      void loadSettings();
      void loadSyncSettings();
      checkDefaultBrowserStatus().catch((err: unknown) => {
        console.error(err);
      });

      const userAgent = navigator.userAgent;
      const isMac = userAgent.includes("Mac");
      setIsMacOS(isMac);
      const isLin = !userAgent.includes("Mac") && !userAgent.includes("Win");
      setIsLinux(isLin);

      if (isMac) {
        loadPermissions();
      }

      const intervalId = setInterval(() => {
        checkDefaultBrowserStatus().catch((err: unknown) => {
          console.error(err);
        });
      }, 2000);

      return () => {
        clearInterval(intervalId);
      };
    }
  }, [
    isOpen,
    loadPermissions,
    checkDefaultBrowserStatus,
    loadSettings,
    loadSyncSettings,
  ]);

  useEffect(() => {
    if (isOpen && !isLanguageLoading) {
      setSelectedLanguage(currentLanguage);
      setOriginalLanguage(currentLanguage);
    }
  }, [isOpen, currentLanguage, isLanguageLoading]);

  useEffect(() => {
    if (isMacOS) {
      const permissionList: PermissionInfo[] = [
        {
          permission_type: "microphone",
          isGranted: isMicrophoneAccessGranted,
          description: getPermissionDescription("microphone"),
        },
        {
          permission_type: "camera",
          isGranted: isCameraAccessGranted,
          description: getPermissionDescription("camera"),
        },
      ];
      setPermissions(permissionList);
    } else {
      setPermissions([]);
    }
  }, [
    isMacOS,
    isMicrophoneAccessGranted,
    isCameraAccessGranted,
    getPermissionDescription,
  ]);

  const hasChanges =
    settings.theme !== originalSettings.theme ||
    settings.api_enabled !== originalSettings.api_enabled ||
    settings.search_engine !== originalSettings.search_engine ||
    selectedLanguage !== originalLanguage ||
    (settings.theme === "custom" &&
      JSON.stringify(customThemeState.colors) !==
        JSON.stringify(originalSettings.custom_theme ?? {})) ||
    (settings.theme !== "custom" &&
      JSON.stringify(settings.custom_theme ?? {}) !==
        JSON.stringify(originalSettings.custom_theme ?? {})) ||
    settings.disable_auto_updates !== originalSettings.disable_auto_updates;

  return (
    <>
      <Dialog open={isOpen} onOpenChange={handleClose} subPage={subPage}>
        <DialogContent className="max-w-2xl flex flex-col">
          {!subPage && (
            <DialogHeader className="shrink-0">
              <DialogTitle>{t("settings.title")}</DialogTitle>
            </DialogHeader>
          )}

          <AnimatedTabs defaultValue="general">
            <AnimatedTabsList
              className={cn(
                "w-full",
                subPage &&
                  "!bg-transparent !p-0 !h-auto !rounded-none justify-start gap-4",
              )}
            >
              <AnimatedTabsTrigger
                value="general"
                className={cn(
                  "flex-1",
                  subPage &&
                    "!flex-none !rounded-none !bg-transparent !shadow-none data-[state=active]:!bg-transparent data-[state=active]:!text-foreground data-[state=active]:!shadow-none text-muted-foreground hover:text-foreground !px-1 !py-1 text-xs",
                )}
              >
                {t("settings.tabs.general")}
              </AnimatedTabsTrigger>
              <AnimatedTabsTrigger
                value="defaults"
                className={cn(
                  "flex-1",
                  subPage &&
                    "!flex-none !rounded-none !bg-transparent !shadow-none data-[state=active]:!bg-transparent data-[state=active]:!text-foreground data-[state=active]:!shadow-none text-muted-foreground hover:text-foreground !px-1 !py-1 text-xs",
                )}
              >
                {t("settings.tabs.defaults")}
              </AnimatedTabsTrigger>
              <AnimatedTabsTrigger
                value="sync"
                className={cn(
                  "flex-1",
                  subPage &&
                    "!flex-none !rounded-none !bg-transparent !shadow-none data-[state=active]:!bg-transparent data-[state=active]:!text-foreground data-[state=active]:!shadow-none text-muted-foreground hover:text-foreground !px-1 !py-1 text-xs",
                )}
              >
                {t("settings.tabs.sync")}
              </AnimatedTabsTrigger>
              <AnimatedTabsTrigger
                value="account"
                className={cn(
                  "flex-1",
                  subPage &&
                    "!flex-none !rounded-none !bg-transparent !shadow-none data-[state=active]:!bg-transparent data-[state=active]:!text-foreground data-[state=active]:!shadow-none text-muted-foreground hover:text-foreground !px-1 !py-1 text-xs",
                )}
              >
                {t("settings.tabs.account")}
              </AnimatedTabsTrigger>
            </AnimatedTabsList>

            <AnimatedTabsContent value="general" className="mt-4">
              <div className="flex flex-col gap-6 overflow-y-auto flex-1 min-h-0">
                {/* Appearance Section */}
                <div className="space-y-3">
                  <div className="flex items-center gap-2">
                    <LuSettings className="size-4 text-muted-foreground" />
                    <Label className="text-sm font-medium">
                      {t("settings.appearance.title")}
                    </Label>
                  </div>

                  <div className="grid gap-2 pl-6">
                    <Label htmlFor="theme-select" className="text-xs">
                      {t("settings.appearance.theme")}
                    </Label>
                    <Select
                      value={settings.theme}
                      onValueChange={(value) => {
                        updateSetting("theme", value);
                        if (value === "custom") {
                          const tokyoNightTheme = getThemeById("tokyo-night");
                          if (tokyoNightTheme) {
                            setCustomThemeState({
                              selectedThemeId: "tokyo-night",
                              colors: tokyoNightTheme.colors,
                            });
                          }
                        }
                      }}
                    >
                      <SelectTrigger id="theme-select" className="h-8 text-xs">
                        <SelectValue
                          placeholder={t("settings.appearance.selectTheme")}
                        />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="light">
                          {t("settings.appearance.light")}
                        </SelectItem>
                        <SelectItem value="dark">
                          {t("settings.appearance.dark")}
                        </SelectItem>
                        <SelectItem value="system">
                          {t("settings.appearance.system")}
                        </SelectItem>
                        <SelectItem value="custom">
                          {t("common.labels.custom")}
                        </SelectItem>
                      </SelectContent>
                    </Select>
                  </div>

                  {settings.theme === "custom" && (
                    <div className="space-y-3 pl-6">
                      <div className="space-y-2">
                        <Label
                          htmlFor="theme-preset-select"
                          className="text-xs"
                        >
                          {t("settings.appearance.themePreset")}
                        </Label>
                        <Select
                          value={customThemeState.selectedThemeId ?? "custom"}
                          onValueChange={(value) => {
                            if (value === "custom") {
                              setCustomThemeState((prev) => ({
                                ...prev,
                                selectedThemeId: null,
                              }));
                            } else {
                              const theme = getThemeById(value);
                              if (theme) {
                                setCustomThemeState({
                                  selectedThemeId: value,
                                  colors: theme.colors,
                                });
                              }
                            }
                          }}
                        >
                          <SelectTrigger
                            id="theme-preset-select"
                            className="h-8 text-xs"
                          >
                            <SelectValue
                              placeholder={t(
                                "settings.appearance.selectThemePreset",
                              )}
                            />
                          </SelectTrigger>
                          <SelectContent>
                            {THEMES.map((theme) => (
                              <SelectItem key={theme.id} value={theme.id}>
                                {theme.name}
                              </SelectItem>
                            ))}
                            <SelectItem value="custom">
                              {t("settings.appearance.yourOwn")}
                            </SelectItem>
                          </SelectContent>
                        </Select>
                      </div>

                      <div className="text-xs font-medium">
                        {t("settings.appearance.customColors")}
                      </div>
                      <div className="grid grid-cols-4 gap-3">
                        {THEME_VARIABLES.map(({ key, label }) => {
                          const colorValue =
                            customThemeState.colors[key] ?? "#000000";
                          return (
                            <div
                              key={key}
                              className="flex flex-col gap-1 items-center"
                            >
                              <Popover>
                                <PopoverTrigger asChild>
                                  <button
                                    type="button"
                                    aria-label={label}
                                    className="size-8 rounded-md border shadow-sm cursor-pointer"
                                    style={{ backgroundColor: colorValue }}
                                  />
                                </PopoverTrigger>
                                <PopoverContent
                                  className="w-[320px] p-3"
                                  sideOffset={6}
                                >
                                  <ColorPicker
                                    className="p-3 rounded-md border shadow-sm bg-background"
                                    value={colorValue}
                                    onColorChange={([r, g, b, a]) => {
                                      const next = Color({ r, g, b }).alpha(a);
                                      const nextStr = next.hexa();
                                      const newColors = {
                                        ...customThemeState.colors,
                                        [key]: nextStr,
                                      };

                                      const matchingTheme =
                                        getThemeByColors(newColors);

                                      setCustomThemeState({
                                        selectedThemeId:
                                          matchingTheme?.id ?? null,
                                        colors: newColors,
                                      });
                                    }}
                                  >
                                    <ColorPickerSelection className="h-36 rounded" />
                                    <div className="flex gap-3 items-center mt-3">
                                      <ColorPickerEyeDropper />
                                      <div className="grid gap-1 w-full">
                                        <ColorPickerHue />
                                        <ColorPickerAlpha />
                                      </div>
                                    </div>
                                    <div className="flex gap-2 items-center mt-3">
                                      <ColorPickerOutput />
                                      <ColorPickerFormat />
                                    </div>
                                  </ColorPicker>
                                </PopoverContent>
                              </Popover>
                              <div className="text-[10px] text-muted-foreground text-center leading-tight">
                                {label}
                              </div>
                            </div>
                          );
                        })}
                      </div>
                    </div>
                  )}
                </div>

                {/* Language Section */}
                <div className="space-y-3">
                  <div className="flex items-center gap-2">
                    <LuSettings className="size-4 text-muted-foreground" />
                    <Label className="text-sm font-medium">
                      {t("settings.language.title")}
                    </Label>
                  </div>

                  <div className="grid gap-2 pl-6">
                    <Label htmlFor="language-select" className="text-xs">
                      {t("settings.language.interface")}
                    </Label>
                    <Select
                      value={selectedLanguage ?? "system"}
                      onValueChange={(value) => {
                        setSelectedLanguage(value);
                      }}
                      disabled={isLanguageLoading}
                    >
                      <SelectTrigger
                        id="language-select"
                        className="h-8 text-xs"
                      >
                        <SelectValue
                          placeholder={t("settings.language.selectLanguage")}
                        />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="system">
                          {t("settings.language.systemDefault")}
                        </SelectItem>
                        {supportedLanguages.map((lang) => (
                          <SelectItem key={lang.code} value={lang.code}>
                            {lang.nativeName} ({lang.name})
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </div>
                </div>

                {/* Default Browser Section - hidden in portable mode */}
                {!systemInfo?.portable && (
                  <div className="space-y-3">
                    <div className="flex items-center gap-2">
                      <LuSettings className="size-4 text-muted-foreground" />
                      <Label className="text-sm font-medium">
                        {t("settings.defaultBrowser.title")}
                      </Label>
                      <Badge
                        variant={isDefaultBrowser ? "default" : "secondary"}
                      >
                        {isDefaultBrowser
                          ? t("common.status.active")
                          : t("common.status.inactive")}
                      </Badge>
                    </div>

                    <div className="pl-6">
                      <LoadingButton
                        isLoading={isSettingDefault}
                        onClick={() => {
                          void handleSetDefaultBrowser();
                        }}
                        disabled={isDefaultBrowser}
                        variant={isDefaultBrowser ? "outline" : "default"}
                        size="sm"
                        className="text-xs"
                      >
                        {isDefaultBrowser
                          ? t("settings.defaultBrowser.alreadyDefault")
                          : t("settings.defaultBrowser.setAsDefault")}
                      </LoadingButton>
                    </div>
                  </div>
                )}

                {/* Permissions Section - Only show on macOS */}
                {isMacOS && (
                  <div className="space-y-3">
                    <div className="flex items-center gap-2">
                      <LuSettings className="size-4 text-muted-foreground" />
                      <Label className="text-sm font-medium">
                        {t("settings.permissions.title")}
                      </Label>
                    </div>

                    <div className="pl-6">
                      {isLoadingPermissions ? (
                        <div className="text-xs text-muted-foreground">
                          {t("settings.permissions.loading")}
                        </div>
                      ) : (
                        <div className="space-y-2">
                          {permissions.map((permission) => (
                            <div
                              key={permission.permission_type}
                              className="flex justify-between items-center p-2 rounded-md border text-xs"
                            >
                              <div className="flex items-center gap-x-2">
                                {getPermissionIcon(permission.permission_type)}
                                <span>
                                  {getPermissionDisplayName(
                                    permission.permission_type,
                                  )}
                                </span>
                              </div>
                              <div className="flex items-center gap-x-2">
                                {getStatusBadge(permission.isGranted)}
                                {!permission.isGranted && (
                                  <LoadingButton
                                    size="sm"
                                    isLoading={
                                      requestingPermission ===
                                      permission.permission_type
                                    }
                                    onClick={() => {
                                      void handleRequestPermission(
                                        permission.permission_type,
                                      );
                                    }}
                                    className="h-6 text-[10px]"
                                  >
                                    {t("common.buttons.grant")}
                                  </LoadingButton>
                                )}
                              </div>
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  </div>
                )}

                {/* Integrations Section */}
                <div className="space-y-3">
                  <div className="flex items-center gap-2">
                    <LuSettings className="size-4 text-muted-foreground" />
                    <Label className="text-sm font-medium">
                      {t("settings.integrations.title")}
                    </Label>
                  </div>

                  <div className="pl-6">
                    <RippleButton
                      variant="outline"
                      size="sm"
                      className="text-xs"
                      onClick={onIntegrationsOpen}
                    >
                      {t("integrations.openSettings")}
                    </RippleButton>
                  </div>
                </div>

                {/* DNS Blocklist Section */}
                <div className="space-y-3">
                  <div className="flex items-center gap-2">
                    <LuSettings className="size-4 text-muted-foreground" />
                    <Label className="text-sm font-medium">
                      {t("dnsBlocklist.title")}
                    </Label>
                  </div>

                  <div className="pl-6">
                    <RippleButton
                      variant="outline"
                      size="sm"
                      className="text-xs"
                      onClick={() => setDnsBlocklistDialogOpen(true)}
                    >
                      {t("dnsBlocklist.manageLists")}
                    </RippleButton>
                  </div>
                </div>

                {/* Encryption Section */}
                <div className="space-y-3">
                  <div className="flex items-center gap-2">
                    <LuSettings className="size-4 text-muted-foreground" />
                    <Label className="text-sm font-medium">
                      {t("settings.encryption.title")}
                    </Label>
                  </div>

                  <div className="pl-6 space-y-3">
                    {hasE2ePassword ? (
                      <div className="space-y-2">
                        <div className="flex items-center gap-2">
                          <Badge
                            variant="default"
                            className="text-success-foreground bg-success"
                          >
                            {t("settings.encryption.passwordSet")}
                          </Badge>
                        </div>
                        <div className="flex gap-2 flex-wrap">
                          <Button
                            variant="outline"
                            size="sm"
                            disabled={isRemovingE2e}
                            onClick={() => {
                              setVerifyE2ePassword("");
                              setIsVerifyE2eOpen(true);
                            }}
                            className="h-7 text-xs"
                          >
                            {t("settings.encryption.validatePassword")}
                          </Button>
                          <LoadingButton
                            variant="destructive"
                            size="sm"
                            isLoading={isRemovingE2e}
                            onClick={async () => {
                              setIsRemovingE2e(true);
                              try {
                                await invoke("delete_e2e_password");
                                setHasE2ePassword(false);
                                try {
                                  await invoke(
                                    "rollover_encryption_for_all_entities",
                                  );
                                } catch (rolloverErr) {
                                  console.error(
                                    "Rollover after password removal failed:",
                                    rolloverErr,
                                  );
                                  showErrorToast(String(rolloverErr));
                                }
                                showSuccessToast(
                                  t("settings.encryption.removed"),
                                );
                              } catch (error) {
                                showErrorToast(String(error));
                              } finally {
                                setIsRemovingE2e(false);
                              }
                            }}
                            className="h-7 text-xs"
                          >
                            {t("settings.encryption.removePassword")}
                          </LoadingButton>
                        </div>
                      </div>
                    ) : (
                      <div className="space-y-2">
                        <Input
                          type="password"
                          placeholder={t(
                            "settings.encryption.passwordPlaceholder",
                          )}
                          value={e2ePassword}
                          onChange={(e) => {
                            setE2ePassword(e.target.value);
                            setE2eError("");
                          }}
                          className="h-8 text-xs"
                        />
                        <Input
                          type="password"
                          placeholder={t(
                            "settings.encryption.confirmPlaceholder",
                          )}
                          value={e2ePasswordConfirm}
                          onChange={(e) => {
                            setE2ePasswordConfirm(e.target.value);
                            setE2eError("");
                          }}
                          className="h-8 text-xs"
                        />
                        {e2eError && (
                          <p className="text-xs text-destructive">{e2eError}</p>
                        )}
                        <LoadingButton
                          variant="default"
                          size="sm"
                          isLoading={isSavingE2e}
                          onClick={async () => {
                            if (e2ePassword.length < 8) {
                              setE2eError(
                                t("settings.encryption.passwordTooShort"),
                              );
                              return;
                            }
                            if (e2ePassword !== e2ePasswordConfirm) {
                              setE2eError(
                                t("settings.encryption.passwordMismatch"),
                              );
                              return;
                            }
                            setIsSavingE2e(true);
                            try {
                              await invoke("set_e2e_password", {
                                password: e2ePassword,
                              });
                              setHasE2ePassword(true);
                              setE2ePassword("");
                              setE2ePasswordConfirm("");
                              try {
                                await invoke(
                                  "rollover_encryption_for_all_entities",
                                );
                              } catch (rolloverErr) {
                                console.error(
                                  "Rollover after password set failed:",
                                  rolloverErr,
                                );
                                showErrorToast(String(rolloverErr));
                              }
                              showSuccessToast(
                                t("settings.encryption.passwordSaved"),
                              );
                            } catch (error) {
                              showErrorToast(String(error));
                            } finally {
                              setIsSavingE2e(false);
                            }
                          }}
                          className="h-8 text-xs"
                        >
                          {t("settings.encryption.setPassword")}
                        </LoadingButton>
                      </div>
                    )}
                  </div>
                </div>

                {/* Advanced Section */}
                <div className="space-y-3">
                  <div className="flex items-center gap-2">
                    <LuSettings className="size-4 text-muted-foreground" />
                    <Label className="text-sm font-medium">
                      {t("settings.advanced.title")}
                    </Label>
                  </div>

                  <div className="pl-6 space-y-2">
                    {!isLinux && (
                      <div className="flex items-center gap-x-3 p-2 rounded-md border">
                        <Checkbox
                          id="disable-auto-updates"
                          checked={settings.disable_auto_updates ?? false}
                          onCheckedChange={(checked) => {
                            updateSetting(
                              "disable_auto_updates",
                              checked as boolean,
                            );
                          }}
                        />
                        <div className="space-y-0.5">
                          <Label
                            htmlFor="disable-auto-updates"
                            className="text-xs font-medium"
                          >
                            {t("settings.disableAutoUpdates")}
                          </Label>
                        </div>
                      </div>
                    )}

                    <div className="flex items-center gap-x-3 p-2 rounded-md border">
                      <Checkbox
                        id="keep-decrypted-profiles-in-ram"
                        checked={
                          settings.keep_decrypted_profiles_in_ram ?? false
                        }
                        onCheckedChange={(checked) => {
                          updateSetting(
                            "keep_decrypted_profiles_in_ram",
                            checked as boolean,
                          );
                        }}
                      />
                      <div className="space-y-0.5">
                        <Label
                          htmlFor="keep-decrypted-profiles-in-ram"
                          className="text-xs font-medium"
                        >
                          {t("settings.keepDecryptedProfilesInRam")}
                        </Label>
                      </div>
                    </div>

                    <LoadingButton
                      isLoading={isClearingCache}
                      onClick={() => {
                        void handleClearCache();
                      }}
                      variant="outline"
                      size="sm"
                      className="text-xs"
                    >
                      {t("settings.advanced.clearCache")}
                    </LoadingButton>

                    <div className="grid grid-cols-2 gap-2">
                      <RippleButton
                        variant="outline"
                        size="sm"
                        className="text-xs"
                        onClick={async () => {
                          try {
                            const content =
                              await invoke<string>("read_log_files");
                            await writeClipboardText(content);
                            showSuccessToast(
                              t("settings.advanced.copyLogsSuccess"),
                            );
                          } catch (err) {
                            showErrorToast(String(err));
                          }
                        }}
                      >
                        {t("settings.advanced.copyLogs")}
                      </RippleButton>
                      <RippleButton
                        variant="outline"
                        size="sm"
                        className="text-xs"
                        onClick={async () => {
                          try {
                            await invoke("open_log_directory");
                          } catch (err) {
                            showErrorToast(String(err));
                          }
                        }}
                      >
                        {t("settings.advanced.openLogDir")}
                      </RippleButton>
                    </div>
                  </div>
                </div>

                {/* System Info */}
                {systemInfo && (
                  <div className="pt-2 border-t">
                    <p className="text-xs text-muted-foreground font-mono whitespace-pre-line select-all">
                      {`Dudu Browser ${systemInfo.app_version}\n${systemInfo.os} ${systemInfo.arch}${systemInfo.portable ? " (portable)" : ""}`}
                    </p>
                  </div>
                )}
              </div>
            </AnimatedTabsContent>

            <AnimatedTabsContent value="defaults" className="mt-4">
              <div className="flex flex-col gap-6 overflow-y-auto flex-1 min-h-0">
                {/* Search Engine Section */}
                <div className="space-y-3">
                  <Label className="text-sm font-medium">
                    {t("settings.defaults.searchEngine")}
                  </Label>
                  <div className="space-y-2">
                    <Label htmlFor="search-engine-select" className="text-xs">
                      {t("settings.defaults.searchEngineLabel")}
                    </Label>
                    <Select
                      value={settings.search_engine ?? "google"}
                      onValueChange={(value) => {
                        updateSetting("search_engine", value);
                      }}
                    >
                      <SelectTrigger
                        id="search-engine-select"
                        className="h-8 text-xs"
                      >
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="google">Google</SelectItem>
                        <SelectItem value="bing">Bing</SelectItem>
                        <SelectItem value="duckduckgo">DuckDuckGo</SelectItem>
                        <SelectItem value="yahoo">Yahoo</SelectItem>
                      </SelectContent>
                    </Select>
                    <p className="text-xs text-muted-foreground">
                      {t("settings.defaults.searchEngineDescription")}
                    </p>
                  </div>
                </div>
              </div>
            </AnimatedTabsContent>

            <AnimatedTabsContent value="sync" className="mt-4">
              <div className="flex flex-col gap-6 overflow-y-auto flex-1 min-h-0">
                {/* Cloud Sync Status */}
                <div className="space-y-3">
                  <div className="flex items-center gap-2">
                    <LuCloud className="size-4 text-muted-foreground" />
                    <Label className="text-sm font-medium">
                      {t("settings.sync.cloudSync")}
                    </Label>
                  </div>

                  <div className="pl-6 space-y-3">
                    {isLoggedIn && user ? (
                      <div className="space-y-2">
                        <div className="flex items-center gap-2">
                          <Badge
                            variant="default"
                            className="text-success-foreground bg-success"
                          >
                            {t("sync.status.connected")}
                          </Badge>
                          <span className="text-xs text-muted-foreground">
                            {user.email}
                          </span>
                        </div>
                        <p className="text-xs text-muted-foreground">
                          {t("settings.sync.cloudConnectedDescription", {
                            plan: user.plan,
                          })}
                        </p>
                      </div>
                    ) : (
                      <div className="space-y-2">
                        <p className="text-xs text-muted-foreground">
                          {t("settings.sync.cloudNotConnected")}
                        </p>
                        <Button
                          size="sm"
                          onClick={onSyncOpen}
                          className="h-8 text-xs gap-1.5"
                        >
                          <LuCloud className="size-3" />
                          {t("settings.sync.setupCloudSync")}
                        </Button>
                      </div>
                    )}
                  </div>
                </div>

                {/* Self-Hosted Sync Section */}
                <div className="space-y-3">
                  <div className="flex items-center gap-2">
                    <LuCloud className="size-4 text-muted-foreground" />
                    <Label className="text-sm font-medium">
                      {t("settings.sync.selfHosted")}
                    </Label>
                  </div>

                  <div className="pl-6 space-y-3">
                    <div className="space-y-2">
                      <Label htmlFor="sync-server-url" className="text-xs">
                        {t("sync.serverUrl")}
                      </Label>
                      <Input
                        id="sync-server-url"
                        type="url"
                        placeholder={t("sync.serverUrlPlaceholder")}
                        value={syncServerUrl}
                        onChange={(e) => {
                          setSyncServerUrl(e.target.value);
                          setConnectionStatus("unknown");
                        }}
                        className="h-8 text-xs"
                        autoComplete="off"
                        spellCheck={false}
                      />
                    </div>

                    <div className="space-y-2">
                      <Label htmlFor="sync-token" className="text-xs">
                        {t("sync.token")}
                      </Label>
                      <Input
                        id="sync-token"
                        type="password"
                        placeholder={t("sync.tokenPlaceholder")}
                        value={syncToken}
                        onChange={(e) => {
                          setSyncToken(e.target.value);
                          setConnectionStatus("unknown");
                        }}
                        className="h-8 text-xs"
                        autoComplete="off"
                        spellCheck={false}
                      />
                    </div>

                    <div className="flex items-center gap-2 text-xs">
                      <span className="text-muted-foreground">
                        {t("account.selfHosted.connectionStatus")}
                      </span>
                      {connectionStatus === "connected" && (
                        <Badge
                          variant="default"
                          className="text-success-foreground bg-success"
                        >
                          {t("sync.status.connected")}
                        </Badge>
                      )}
                      {connectionStatus === "error" && (
                        <Badge variant="destructive">
                          {t("sync.status.error")}
                        </Badge>
                      )}
                      {connectionStatus === "testing" && (
                        <Badge variant="secondary">
                          {t("sync.status.syncing")}
                        </Badge>
                      )}
                      {connectionStatus === "unknown" && (
                        <Badge variant="secondary">
                          {t("account.selfHosted.statusUnknown")}
                        </Badge>
                      )}
                    </div>

                    <div className="flex gap-2">
                      <LoadingButton
                        size="sm"
                        variant="outline"
                        isLoading={isTestingConnection}
                        disabled={!syncServerUrl || isSavingSync}
                        onClick={() => void handleTestSyncConnection()}
                        className="h-8 text-xs"
                      >
                        {t("account.selfHosted.testConnection")}
                      </LoadingButton>
                      <LoadingButton
                        size="sm"
                        isLoading={isSavingSync}
                        disabled={
                          !syncServerUrl || !syncToken || isTestingConnection
                        }
                        onClick={() => void handleSaveSyncSettings()}
                        className="h-8 text-xs"
                      >
                        {t("common.buttons.save")}
                      </LoadingButton>
                    </div>
                  </div>
                </div>
              </div>
            </AnimatedTabsContent>

            <AnimatedTabsContent value="account" className="mt-4">
              <div className="flex flex-col gap-6 overflow-y-auto flex-1 min-h-0">
                {/* Subscription Info */}
                <div className="space-y-3">
                  <div className="flex items-center gap-2">
                    <LuUser className="size-4 text-muted-foreground" />
                    <Label className="text-sm font-medium">
                      {t("settings.account.subscription")}
                    </Label>
                  </div>

                  <div className="pl-6">
                    {isLoggedIn && user ? (
                      <div className="space-y-3">
                        <div className="grid grid-cols-2 gap-2 text-xs">
                          <div className="rounded-md bg-muted/40 border border-border px-3 py-2">
                            <p className="text-[10px] uppercase tracking-wide text-muted-foreground">
                              {t("account.fields.plan")}
                            </p>
                            <p className="mt-0.5 font-medium uppercase">
                              {user.plan}
                            </p>
                          </div>
                          <div className="rounded-md bg-muted/40 border border-border px-3 py-2">
                            <p className="text-[10px] uppercase tracking-wide text-muted-foreground">
                              {t("account.fields.status")}
                            </p>
                            <p className="mt-0.5">
                              {user.subscriptionStatus ?? "—"}
                            </p>
                          </div>
                          {user.teamRole && (
                            <div className="rounded-md bg-muted/40 border border-border px-3 py-2">
                              <p className="text-[10px] uppercase tracking-wide text-muted-foreground">
                                {t("account.fields.teamRole")}
                              </p>
                              <p className="mt-0.5">{user.teamRole}</p>
                            </div>
                          )}
                          {user.planPeriod && (
                            <div className="rounded-md bg-muted/40 border border-border px-3 py-2">
                              <p className="text-[10px] uppercase tracking-wide text-muted-foreground">
                                {t("account.fields.period")}
                              </p>
                              <p className="mt-0.5">{user.planPeriod}</p>
                            </div>
                          )}
                        </div>

                        <Button
                          size="sm"
                          variant="outline"
                          onClick={onSyncOpen}
                          className="h-8 text-xs gap-1.5"
                        >
                          <LuExternalLink className="size-3" />
                          {t("settings.account.manageSubscription")}
                        </Button>
                      </div>
                    ) : (
                      <div className="space-y-2">
                        <p className="text-xs text-muted-foreground">
                          {t("account.signedOutDescription")}
                        </p>
                        <Button
                          size="sm"
                          onClick={onSyncOpen}
                          className="h-8 text-xs gap-1.5"
                        >
                          <LuCloud className="size-3" />
                          {t("account.signIn")}
                        </Button>
                      </div>
                    )}
                  </div>
                </div>
              </div>
            </AnimatedTabsContent>
          </AnimatedTabs>

          {subPage ? (
            <div className="shrink-0 flex items-center justify-end gap-2 pt-2 border-t border-border">
              <LoadingButton
                size="sm"
                isLoading={isSaving}
                onClick={() => {
                  void handleSave();
                }}
                disabled={isLoading || !hasChanges}
              >
                {t("common.buttons.saveSettings")}
              </LoadingButton>
            </div>
          ) : (
            <DialogFooter className="shrink-0">
              <RippleButton variant="outline" onClick={handleClose}>
                {t("common.buttons.cancel")}
              </RippleButton>
              <LoadingButton
                isLoading={isSaving}
                onClick={() => {
                  void handleSave();
                }}
                disabled={isLoading || !hasChanges}
              >
                {t("common.buttons.saveSettings")}
              </LoadingButton>
            </DialogFooter>
          )}
        </DialogContent>
      </Dialog>
      <DnsBlocklistDialog
        isOpen={dnsBlocklistDialogOpen}
        onClose={() => setDnsBlocklistDialogOpen(false)}
      />
      <Dialog
        open={isVerifyE2eOpen}
        onOpenChange={(open) => {
          if (!isVerifyingE2e) {
            setIsVerifyE2eOpen(open);
            if (!open) setVerifyE2ePassword("");
          }
        }}
      >
        <DialogContent className="max-w-md">
          <DialogHeader>
            <DialogTitle>
              {t("settings.encryption.validateDialog.title")}
            </DialogTitle>
            <DialogDescription>
              {t("settings.encryption.validateDialog.description")}
            </DialogDescription>
          </DialogHeader>
          <div className="space-y-3">
            <Input
              type="password"
              placeholder={t("settings.encryption.passwordPlaceholder")}
              value={verifyE2ePassword}
              autoFocus
              onChange={(e) => setVerifyE2ePassword(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && verifyE2ePassword.length > 0) {
                  e.preventDefault();
                  void (async () => {
                    setIsVerifyingE2e(true);
                    try {
                      const ok = await invoke<boolean>("verify_e2e_password", {
                        password: verifyE2ePassword,
                      });
                      if (ok) {
                        showSuccessToast(
                          t("settings.encryption.validateDialog.matchToast"),
                        );
                        setIsVerifyE2eOpen(false);
                        setVerifyE2ePassword("");
                      } else {
                        showErrorToast(
                          t("settings.encryption.validateDialog.mismatchToast"),
                        );
                      }
                    } catch (error) {
                      showErrorToast(String(error));
                    } finally {
                      setIsVerifyingE2e(false);
                    }
                  })();
                }
              }}
            />
          </div>
          <DialogFooter>
            <Button
              variant="outline"
              disabled={isVerifyingE2e}
              onClick={() => {
                setIsVerifyE2eOpen(false);
                setVerifyE2ePassword("");
              }}
            >
              {t("common.buttons.cancel")}
            </Button>
            <LoadingButton
              isLoading={isVerifyingE2e}
              disabled={verifyE2ePassword.length === 0}
              onClick={async () => {
                setIsVerifyingE2e(true);
                try {
                  const ok = await invoke<boolean>("verify_e2e_password", {
                    password: verifyE2ePassword,
                  });
                  if (ok) {
                    showSuccessToast(
                      t("settings.encryption.validateDialog.matchToast"),
                    );
                    setIsVerifyE2eOpen(false);
                    setVerifyE2ePassword("");
                  } else {
                    showErrorToast(
                      t("settings.encryption.validateDialog.mismatchToast"),
                    );
                  }
                } catch (error) {
                  showErrorToast(String(error));
                } finally {
                  setIsVerifyingE2e(false);
                }
              }}
            >
              {t("settings.encryption.validateDialog.submit")}
            </LoadingButton>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
