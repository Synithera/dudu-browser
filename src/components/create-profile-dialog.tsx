"use client";

import { invoke } from "@tauri-apps/api/core";
import {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { GoPlus } from "react-icons/go";
import { LuCheck, LuChevronsUpDown } from "react-icons/lu";
import { LoadingButton } from "@/components/loading-button";
import { OptionCard } from "@/components/option-card";
import { ProxyFormDialog } from "@/components/proxy-form-dialog";
import { StepIndicator } from "@/components/step-indicator";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import {
  Dialog,
  DialogContent,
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
import { ScrollArea } from "@/components/ui/scroll-area";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { WayfernConfigForm } from "@/components/wayfern-config-form";
import { useBrowserDownload } from "@/hooks/use-browser-download";
import { useProxyEvents } from "@/hooks/use-proxy-events";
import { useVpnEvents } from "@/hooks/use-vpn-events";
import { getBrowserIcon } from "@/lib/browser-utils";
import { cn } from "@/lib/utils";
import type { BrowserReleaseTypes, WayfernConfig, WayfernOS } from "@/types";

const getCurrentOS = (): WayfernOS => {
  if (typeof navigator === "undefined") return "linux";
  const platform = navigator.platform.toLowerCase();
  if (platform.includes("win")) return "windows";
  if (platform.includes("mac")) return "macos";
  return "linux";
};

import { RippleButton } from "./ui/ripple";

type BrowserTypeString = "camoufox" | "wayfern";
type CreateBrowserType = "wayfern";
type ProxyOptionType = "none" | "manual";

interface CreateProfileDialogProps {
  isOpen: boolean;
  onClose: () => void;
  onCreateProfile: (profileData: {
    name: string;
    browserStr: CreateBrowserType;
    version: string;
    releaseType: string;
    proxyId?: string;
    vpnId?: string;
    wayfernConfig?: WayfernConfig;
    groupId?: string;
    extensionGroupId?: string;
    ephemeral?: boolean;
    dnsBlocklist?: string;
    launchHook?: string;
    password?: string;
  }) => Promise<void>;
  selectedGroupId?: string;
  crossOsUnlocked?: boolean;
}

export function CreateProfileDialog({
  isOpen,
  onClose,
  onCreateProfile,
  selectedGroupId,
  crossOsUnlocked = false,
}: CreateProfileDialogProps) {
  const { t } = useTranslation();

  // ── Wizard state ──────────────────────────────────────────
  const [wizardStep, setWizardStep] = useState<1 | 2 | 3>(1);
  const [profileName, setProfileName] = useState("");
  const [selectedBrowser, setSelectedBrowser] =
    useState<CreateBrowserType | null>(null);
  const [proxyOptionType, setProxyOptionType] =
    useState<ProxyOptionType>("none");
  const [selectedProxyId, setSelectedProxyId] = useState<string>();
  const [proxyPopoverOpen, setProxyPopoverOpen] = useState(false);

  // ── Config state (moved from Step 2 in old flow) ──────────
  const [dnsBlocklist, setDnsBlocklist] = useState<string>("");
  const [launchHook, setLaunchHook] = useState("");
  const [ephemeral, setEphemeral] = useState(false);
  const [enablePassword, setEnablePassword] = useState(false);
  const [password, setPassword] = useState("");
  const [passwordConfirm, setPasswordConfirm] = useState("");
  const [passwordError, setPasswordError] = useState<string | null>(null);
  const [selectedExtensionGroupId, setSelectedExtensionGroupId] =
    useState<string>();

  // ── Browser config ─────────────────────────────────────────
  const [wayfernConfig, setWayfernConfig] = useState<WayfernConfig>(() => ({
    os: getCurrentOS() as WayfernOS,
  }));

  // ── Data loading ──────────────────────────────────────────
  const [_supportedBrowsers, setSupportedBrowsers] = useState<string[]>([]);
  const { storedProxies } = useProxyEvents();
  const { vpnConfigs } = useVpnEvents();
  const [showProxyForm, setShowProxyForm] = useState(false);
  const [isCreating, setIsCreating] = useState(false);
  const [extensionGroups, setExtensionGroups] = useState<
    { id: string; name: string; extension_ids: string[] }[]
  >([]);
  const [releaseTypes, setReleaseTypes] = useState<BrowserReleaseTypes>();
  const [isLoadingReleaseTypes, setIsLoadingReleaseTypes] = useState(false);
  const [releaseTypesError, setReleaseTypesError] = useState<string | null>(
    null,
  );
  const loadingBrowserRef = useRef<string | null>(null);
  const proxyListboxId = useId();
  const PASSWORD_MIN_LEN = 8;

  const {
    isBrowserDownloading,
    downloadBrowser,
    loadDownloadedVersions,
    isVersionDownloaded,
    downloadedVersionsMap,
  } = useBrowserDownload();

  // Load extension groups
  useEffect(() => {
    if (isOpen) {
      void invoke<{ id: string; name: string; extension_ids: string[] }[]>(
        "list_extension_groups",
      )
        .then(setExtensionGroups)
        .catch(() => setExtensionGroups([]));
    }
  }, [isOpen]);

  const loadSupportedBrowsers = useCallback(async () => {
    try {
      const browsers = await invoke<string[]>("get_supported_browsers");
      setSupportedBrowsers(browsers);
    } catch (error) {
      console.error("Failed to load supported browsers:", error);
    }
  }, []);

  const checkAndDownloadGeoIPDatabase = useCallback(async () => {
    try {
      const isAvailable = await invoke<boolean>("is_geoip_database_available");
      if (!isAvailable) {
        console.log("GeoIP database not available, downloading...");
        await invoke("download_geoip_database");
      }
    } catch (error) {
      console.error("Failed to check/download GeoIP database:", error);
    }
  }, []);

  const loadReleaseTypes = useCallback(
    async (browser: string) => {
      loadingBrowserRef.current = browser;
      setIsLoadingReleaseTypes(true);
      setReleaseTypesError(null);

      try {
        const rawReleaseTypes = await invoke<BrowserReleaseTypes>(
          "get_browser_release_types",
          { browserStr: browser },
        );
        await loadDownloadedVersions(browser);

        if (loadingBrowserRef.current === browser) {
          const filtered: BrowserReleaseTypes = {};
          if (rawReleaseTypes.stable) filtered.stable = rawReleaseTypes.stable;
          setReleaseTypes(filtered);
          setReleaseTypesError(null);
        }
      } catch (error) {
        console.error(`Failed to load release types for ${browser}:`, error);
        try {
          const downloaded = await loadDownloadedVersions(browser);
          if (loadingBrowserRef.current === browser && downloaded.length > 0) {
            const fallback: BrowserReleaseTypes = {};
            fallback.stable = downloaded[0];
            setReleaseTypes(fallback);
            setReleaseTypesError(null);
          } else if (loadingBrowserRef.current === browser) {
            setReleaseTypesError(
              "Failed to fetch browser versions. Please check your internet connection and try again.",
            );
          }
        } catch (e) {
          console.error(
            `Failed to load downloaded versions for ${browser}:`,
            e,
          );
          if (loadingBrowserRef.current === browser) {
            setReleaseTypesError(
              "Failed to fetch browser versions. Please check your internet connection and try again.",
            );
          }
        }
      } finally {
        if (loadingBrowserRef.current === browser) {
          loadingBrowserRef.current = null;
          setIsLoadingReleaseTypes(false);
        }
      }
    },
    [loadDownloadedVersions],
  );

  // Load data when dialog opens / browser changes
  useEffect(() => {
    if (isOpen) {
      void loadSupportedBrowsers();
    }
  }, [isOpen, loadSupportedBrowsers]);

  useEffect(() => {
    if (selectedBrowser) {
      loadingBrowserRef.current = null;
      setReleaseTypes({});
      void loadReleaseTypes(selectedBrowser);
      void checkAndDownloadGeoIPDatabase();
    }
  }, [selectedBrowser, loadReleaseTypes, checkAndDownloadGeoIPDatabase]);

  useEffect(() => {
    if (isOpen) {
      setSelectedBrowser("wayfern");
    }
  }, [isOpen]);

  const getBestAvailableVersion = useCallback(
    (_browserType?: string) => {
      if (!releaseTypes) return null;
      if (releaseTypes.stable) {
        return { version: releaseTypes.stable, releaseType: "stable" as const };
      }
      return null;
    },
    [releaseTypes],
  );

  const getCreatableVersion = useCallback(
    (browserType?: string) => {
      const bestVersion = getBestAvailableVersion(browserType);
      if (bestVersion && isVersionDownloaded(bestVersion.version)) {
        return bestVersion;
      }
      const browserDownloaded = downloadedVersionsMap[browserType ?? ""] ?? [];
      if (browserDownloaded.length > 0) {
        return {
          version: browserDownloaded[0],
          releaseType: "stable" as const,
        };
      }
      return null;
    },
    [getBestAvailableVersion, isVersionDownloaded, downloadedVersionsMap],
  );

  const handleDownload = async (browserStr: string) => {
    const bestVersion = getBestAvailableVersion(browserStr);
    if (!bestVersion) return;
    try {
      await downloadBrowser(browserStr, bestVersion.version);
    } catch (error) {
      console.error("Failed to download browser:", error);
    }
  };

  const isBrowserVersionAvailable = useCallback(
    (browserStr: string) => {
      const bestVersion = getBestAvailableVersion(browserStr);
      return bestVersion && isVersionDownloaded(bestVersion.version);
    },
    [isVersionDownloaded, getBestAvailableVersion],
  );

  const isBrowserCurrentlyDownloading = useCallback(
    (browserStr: string) => isBrowserDownloading(browserStr),
    [isBrowserDownloading],
  );

  // ── Wizard navigation ─────────────────────────────────────
  const step1Complete = useMemo(() => {
    return (
      profileName.trim().length > 0 &&
      selectedBrowser !== null &&
      !isBrowserCurrentlyDownloading(selectedBrowser) &&
      getCreatableVersion(selectedBrowser) !== null
    );
  }, [
    profileName,
    selectedBrowser,
    isBrowserCurrentlyDownloading,
    getCreatableVersion,
  ]);

  const handleNext = () => {
    if (wizardStep === 1 && step1Complete) {
      setWizardStep(2);
    } else if (wizardStep === 2) {
      setWizardStep(3);
    }
  };

  const handleBack = () => {
    if (wizardStep === 2) {
      setWizardStep(1);
    } else if (wizardStep === 3) {
      setWizardStep(2);
    }
  };

  // ── Create ─────────────────────────────────────────────────
  const handleCreate = async () => {
    if (!profileName.trim() || !selectedBrowser) return;

    if (enablePassword && !ephemeral) {
      if (password.length < PASSWORD_MIN_LEN) {
        setPasswordError(
          t("profilePassword.errors.tooShort", { min: PASSWORD_MIN_LEN }),
        );
        return;
      }
      if (password !== passwordConfirm) {
        setPasswordError(t("profilePassword.errors.mismatch"));
        return;
      }
    }
    setPasswordError(null);
    setIsCreating(true);

    const isVpnSelection = selectedProxyId?.startsWith("vpn-") ?? false;
    const resolvedProxyId = isVpnSelection ? undefined : selectedProxyId;
    const resolvedVpnId =
      isVpnSelection && selectedProxyId ? selectedProxyId.slice(4) : undefined;
    const passwordToSet =
      enablePassword && !ephemeral && password.length >= PASSWORD_MIN_LEN
        ? password
        : undefined;

    try {
      const bestWayfernVersion = getCreatableVersion("wayfern");
      if (!bestWayfernVersion) return;

      await onCreateProfile({
        name: profileName.trim(),
        browserStr: "wayfern",
        version: bestWayfernVersion.version,
        releaseType: bestWayfernVersion.releaseType,
        proxyId: resolvedProxyId,
        vpnId: resolvedVpnId,
        wayfernConfig: { ...wayfernConfig },
        groupId:
          selectedGroupId && selectedGroupId !== "__all__"
            ? selectedGroupId
            : undefined,
        extensionGroupId: selectedExtensionGroupId,
        ephemeral,
        dnsBlocklist: dnsBlocklist || undefined,
        launchHook: launchHook.trim() || undefined,
        password: passwordToSet,
      });

      handleClose();
    } catch (error) {
      console.error("Failed to create profile:", error);
    } finally {
      setIsCreating(false);
    }
  };

  const handleClose = () => {
    loadingBrowserRef.current = null;
    setProfileName("");
    setWizardStep(1);
    setSelectedBrowser(null);
    setProxyOptionType("none");
    setSelectedProxyId(undefined);
    setLaunchHook("");
    setReleaseTypes({});
    setIsLoadingReleaseTypes(false);
    setReleaseTypesError(null);
    setDnsBlocklist("");
    setEphemeral(false);
    setEnablePassword(false);
    setPassword("");
    setPasswordConfirm("");
    setPasswordError(null);
    setWayfernConfig({ os: getCurrentOS() as WayfernOS });
    onClose();
  };

  const updateWayfernConfig = (key: keyof WayfernConfig, value: unknown) => {
    setWayfernConfig((prev) => ({ ...prev, [key]: value }));
  };

  // ── Render helpers ────────────────────────────────────────
  const renderBrowserIcon = (browser: BrowserTypeString) => {
    const IconComponent = getBrowserIcon(browser);
    return IconComponent ? <IconComponent className="size-5" /> : null;
  };

  const selectedProxyLabel = useMemo(() => {
    if (!selectedProxyId) return t("createProfile.wizard.step2.selectProxy");
    if (selectedProxyId.startsWith("vpn-")) {
      const vpn = vpnConfigs.find((v) => v.id === selectedProxyId.slice(4));
      return vpn
        ? `WG — ${vpn.name}`
        : t("createProfile.wizard.step2.selectProxy");
    }
    const proxy = storedProxies.find((p) => p.id === selectedProxyId);
    return proxy?.name ?? t("createProfile.wizard.step2.selectProxy");
  }, [selectedProxyId, vpnConfigs, storedProxies, t]);

  const hasProxies = storedProxies.length > 0 || vpnConfigs.length > 0;

  const step3ProxyLabel = useMemo(() => {
    if (proxyOptionType === "none") {
      return t("createProfile.wizard.step3.proxyNone");
    }
    if (!selectedProxyId) return t("createProfile.wizard.step2.noProxy");
    if (selectedProxyId.startsWith("vpn-")) {
      const vpn = vpnConfigs.find((v) => v.id === selectedProxyId.slice(4));
      return vpn
        ? `WireGuard — ${vpn.name}`
        : t("createProfile.wizard.step3.proxyNone");
    }
    const proxy = storedProxies.find((p) => p.id === selectedProxyId);
    return proxy?.name ?? t("createProfile.wizard.step3.proxyNone");
  }, [proxyOptionType, selectedProxyId, vpnConfigs, storedProxies, t]);

  return (
    <Dialog open={isOpen} onOpenChange={handleClose}>
      <DialogContent className="w-[520px] max-w-[520px] max-h-[90vh] flex flex-col">
        <DialogHeader className="flex-shrink-0 pb-2">
          <DialogTitle className="text-center">
            {t("createProfile.title")}
          </DialogTitle>
        </DialogHeader>

        {/* Step Indicator */}
        <StepIndicator currentStep={wizardStep} totalSteps={3} />

        <div className="border-t my-2" />

        <ScrollArea className="overflow-y-auto flex-1">
          <div className="w-full max-w-md mx-auto">
            {/* ── STEP 1: Details ── */}
            {wizardStep === 1 && (
              <div className="space-y-6 py-4">
                {/* Step label */}
                <div>
                  <h2 className="text-base font-semibold text-foreground">
                    {t("createProfile.wizard.step1.details")}
                  </h2>
                  <p className="text-xs text-muted-foreground mt-1">
                    {t("createProfile.wizard.step1.detailsDescription")}
                  </p>
                </div>

                {/* Profile Name */}
                <div className="space-y-2">
                  <Label htmlFor="profile-name">
                    {t("createProfile.wizard.step1.profileName")}
                  </Label>
                  <Input
                    id="profile-name"
                    value={profileName}
                    onChange={(e) => setProfileName(e.target.value)}
                    placeholder={t(
                      "createProfile.wizard.step1.profileNamePlaceholder",
                    )}
                    autoFocus
                  />
                </div>

                {/* Browser Selection */}
                <div className="space-y-2">
                  <Label>{t("createProfile.wizard.step1.browser")}</Label>
                  <p className="text-xs text-muted-foreground">
                    {t("createProfile.wizard.step1.browserDescription")}
                  </p>

                  {/* Download status banners */}
                  {selectedBrowser === "wayfern" && isLoadingReleaseTypes && (
                    <div className="flex gap-2 items-center p-2 rounded-md border text-sm">
                      <div className="size-3 rounded-full border border-muted/40 border-t-primary animate-spin" />
                      <span className="text-muted-foreground text-xs">
                        {t("createProfile.version.fetching")}
                      </span>
                    </div>
                  )}
                  {!isLoadingReleaseTypes && releaseTypesError && (
                    <div className="p-2 rounded-md border border-destructive/50 bg-destructive/10">
                      <p className="text-xs text-destructive">
                        {releaseTypesError}
                      </p>
                      <RippleButton
                        size="sm"
                        variant="outline"
                        onClick={() =>
                          selectedBrowser && loadReleaseTypes(selectedBrowser)
                        }
                        className="mt-1 text-xs"
                      >
                        {t("common.buttons.retry")}
                      </RippleButton>
                    </div>
                  )}

                  {/* Wayfern Card */}
                  <OptionCard
                    selected={selectedBrowser === "wayfern"}
                    onClick={() => setSelectedBrowser("wayfern")}
                    icon={renderBrowserIcon("wayfern")}
                    title={t("createProfile.chromiumLabel")}
                    description={t("createProfile.chromiumSubtitle")}
                    badge="Anti-Detect"
                  />
                </div>

                {/* Download prompt */}
                {selectedBrowser &&
                  !isLoadingReleaseTypes &&
                  !releaseTypesError &&
                  !isBrowserCurrentlyDownloading(selectedBrowser) &&
                  !isBrowserVersionAvailable(selectedBrowser) &&
                  getBestAvailableVersion(selectedBrowser) && (
                    <div className="flex items-center gap-3 p-3 rounded-lg border bg-card">
                      <div className="flex-1">
                        <p className="text-xs text-muted-foreground">
                          {t("createProfile.version.needsDownload", {
                            browser:
                              selectedBrowser === "wayfern"
                                ? "Wayfern"
                                : "Camoufox",
                            version:
                              getBestAvailableVersion(selectedBrowser)?.version,
                          })}
                        </p>
                      </div>
                      <LoadingButton
                        onClick={() => void handleDownload(selectedBrowser)}
                        isLoading={isBrowserCurrentlyDownloading(
                          selectedBrowser,
                        )}
                        size="sm"
                        disabled={isBrowserCurrentlyDownloading(
                          selectedBrowser,
                        )}
                      >
                        {isBrowserCurrentlyDownloading(selectedBrowser)
                          ? t("common.buttons.downloading")
                          : t("common.buttons.download")}
                      </LoadingButton>
                    </div>
                  )}
                {selectedBrowser &&
                  !isLoadingReleaseTypes &&
                  !isBrowserCurrentlyDownloading(selectedBrowser) &&
                  isBrowserVersionAvailable(selectedBrowser) && (
                    <div className="p-2 text-xs rounded-md border text-success flex items-center gap-1.5">
                      <LuCheck className="size-3" />
                      {t("createProfile.version.available", {
                        browser:
                          selectedBrowser === "wayfern"
                            ? "Wayfern"
                            : "Camoufox",
                        version:
                          getBestAvailableVersion(selectedBrowser)?.version,
                      })}
                    </div>
                  )}
                {selectedBrowser &&
                  isBrowserCurrentlyDownloading(selectedBrowser) && (
                    <div className="p-2 text-xs rounded-md border text-muted-foreground">
                      {t("createProfile.version.downloading", {
                        browser:
                          selectedBrowser === "wayfern"
                            ? "Wayfern"
                            : "Camoufox",
                        version:
                          getBestAvailableVersion(selectedBrowser)?.version,
                      })}
                    </div>
                  )}

                {/* Ephemeral & Password (moved from Step 2) */}
                <div className="space-y-3 p-4 rounded-lg border bg-muted/20">
                  <div className="flex items-center gap-x-2">
                    <Checkbox
                      id="ephemeral"
                      checked={ephemeral}
                      onCheckedChange={(c) => setEphemeral(c === true)}
                    />
                    <Label
                      htmlFor="ephemeral"
                      className="text-sm font-medium cursor-pointer"
                    >
                      {t("profiles.ephemeral")}
                    </Label>
                  </div>
                  <p className="text-xs text-muted-foreground ml-6">
                    {t("profiles.ephemeralDescription")}
                  </p>
                </div>

                {!ephemeral && (
                  <div className="space-y-3 p-4 rounded-lg border bg-muted/20">
                    <div className="flex items-center gap-x-2">
                      <Checkbox
                        id="enable-password"
                        checked={enablePassword}
                        onCheckedChange={(c) => {
                          setEnablePassword(c === true);
                          if (c !== true) {
                            setPassword("");
                            setPasswordConfirm("");
                            setPasswordError(null);
                          }
                        }}
                      />
                      <Label
                        htmlFor="enable-password"
                        className="text-sm font-medium cursor-pointer"
                      >
                        {t("createProfile.passwordProtect.label")}
                      </Label>
                    </div>
                    <p className="text-xs text-muted-foreground ml-6">
                      {t("createProfile.passwordProtect.description")}
                    </p>
                    {enablePassword && (
                      <div className="ml-6 space-y-2">
                        <Input
                          type="password"
                          value={password}
                          onChange={(e) => {
                            setPassword(e.target.value);
                            setPasswordError(null);
                          }}
                          placeholder={t("profilePassword.fields.newPassword")}
                          autoComplete="new-password"
                        />
                        <Input
                          type="password"
                          value={passwordConfirm}
                          onChange={(e) => {
                            setPasswordConfirm(e.target.value);
                            setPasswordError(null);
                          }}
                          placeholder={t("profilePassword.fields.confirm")}
                          autoComplete="new-password"
                        />
                        {passwordError && (
                          <p className="text-xs text-destructive">
                            {passwordError}
                          </p>
                        )}
                      </div>
                    )}
                  </div>
                )}
              </div>
            )}

            {/* ── STEP 2: Proxy ── */}
            {wizardStep === 2 && (
              <div className="space-y-6 py-4">
                <div>
                  <h2 className="text-base font-semibold text-foreground">
                    {t("createProfile.wizard.step2.proxy")}
                  </h2>
                  <p className="text-xs text-muted-foreground mt-1">
                    {t("createProfile.wizard.step2.proxyDescription")}
                  </p>
                </div>

                {/* Proxy Option Cards */}
                <div className="space-y-3">
                  <OptionCard
                    selected={proxyOptionType === "none"}
                    onClick={() => {
                      setProxyOptionType("none");
                      setSelectedProxyId(undefined);
                    }}
                    title={t("createProfile.wizard.step2.noProxy")}
                    description={t(
                      "createProfile.wizard.step2.noProxyDescription",
                    )}
                  />

                  <OptionCard
                    selected={proxyOptionType === "manual"}
                    onClick={() => setProxyOptionType("manual")}
                    title={t("createProfile.wizard.step2.manual")}
                    description={t(
                      "createProfile.wizard.step2.manualDescription",
                    )}
                  />
                </div>

                {/* Manual proxy selector */}
                {proxyOptionType === "manual" && (
                  <div className="space-y-3">
                    {hasProxies ? (
                      <Popover
                        open={proxyPopoverOpen}
                        onOpenChange={setProxyPopoverOpen}
                      >
                        <PopoverTrigger asChild>
                          <Button
                            variant="outline"
                            role="combobox"
                            aria-expanded={proxyPopoverOpen}
                            aria-controls={proxyListboxId}
                            className="w-full justify-between font-normal"
                          >
                            {selectedProxyLabel}
                            <LuChevronsUpDown className="ml-2 size-4 shrink-0 opacity-50" />
                          </Button>
                        </PopoverTrigger>
                        <PopoverContent
                          id={proxyListboxId}
                          className="w-[300px] p-0"
                          sideOffset={8}
                        >
                          <Command>
                            <CommandInput
                              placeholder={t("createProfile.proxy.search")}
                            />
                            <CommandList>
                              <CommandEmpty>
                                {t("createProfile.proxy.notFound")}
                              </CommandEmpty>
                              <CommandGroup>
                                <CommandItem
                                  value="__none__"
                                  onSelect={() => {
                                    setSelectedProxyId(undefined);
                                    setProxyPopoverOpen(false);
                                  }}
                                >
                                  <LuCheck
                                    className={cn(
                                      "mr-2 size-4",
                                      !selectedProxyId
                                        ? "opacity-100"
                                        : "opacity-0",
                                    )}
                                  />
                                  {t("common.labels.none")}
                                </CommandItem>
                                {storedProxies.map((proxy) => (
                                  <CommandItem
                                    key={proxy.id}
                                    value={proxy.name}
                                    onSelect={() => {
                                      setSelectedProxyId(proxy.id);
                                      setProxyPopoverOpen(false);
                                    }}
                                  >
                                    <LuCheck
                                      className={cn(
                                        "mr-2 size-4",
                                        selectedProxyId === proxy.id
                                          ? "opacity-100"
                                          : "opacity-0",
                                      )}
                                    />
                                    {proxy.name}
                                  </CommandItem>
                                ))}
                              </CommandGroup>
                              {vpnConfigs.length > 0 && (
                                <CommandGroup heading="VPNs">
                                  {vpnConfigs.map((vpn) => (
                                    <CommandItem
                                      key={vpn.id}
                                      value={`vpn-${vpn.name}`}
                                      onSelect={() => {
                                        setSelectedProxyId(`vpn-${vpn.id}`);
                                        setProxyPopoverOpen(false);
                                      }}
                                    >
                                      <LuCheck
                                        className={cn(
                                          "mr-2 size-4",
                                          selectedProxyId === `vpn-${vpn.id}`
                                            ? "opacity-100"
                                            : "opacity-0",
                                        )}
                                      />
                                      <Badge
                                        variant="outline"
                                        className="text-[10px] px-1 py-0 leading-tight mr-1"
                                      >
                                        WG
                                      </Badge>
                                      {vpn.name}
                                    </CommandItem>
                                  ))}
                                </CommandGroup>
                              )}
                            </CommandList>
                          </Command>
                        </PopoverContent>
                      </Popover>
                    ) : (
                      <div className="flex items-center gap-3 p-3 rounded-lg border text-muted-foreground text-xs">
                        {t("createProfile.wizard.step2.noProxiesAvailable")}
                      </div>
                    )}

                    <RippleButton
                      size="sm"
                      variant="outline"
                      onClick={() => setShowProxyForm(true)}
                      className="w-full"
                    >
                      <GoPlus className="size-3 mr-1" />
                      {t("createProfile.wizard.step2.addProxy")}
                    </RippleButton>
                  </div>
                )}

                {/* DNS Blocklist */}
                <div className="space-y-2">
                  <Label>{t("dnsBlocklist.title")}</Label>
                  <Select
                    value={dnsBlocklist || "none"}
                    onValueChange={(val) =>
                      setDnsBlocklist(val === "none" ? "" : val)
                    }
                  >
                    <SelectTrigger>
                      <SelectValue placeholder={t("dnsBlocklist.none")} />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="none">
                        {t("dnsBlocklist.none")}
                      </SelectItem>
                      <SelectItem value="light">
                        {t("dnsBlocklist.light")}
                      </SelectItem>
                      <SelectItem value="normal">
                        {t("dnsBlocklist.normal")}
                      </SelectItem>
                      <SelectItem value="pro">
                        {t("dnsBlocklist.pro")}
                      </SelectItem>
                      <SelectItem value="pro_plus">
                        {t("dnsBlocklist.proPlus")}
                      </SelectItem>
                      <SelectItem value="ultimate">
                        {t("dnsBlocklist.ultimate")}
                      </SelectItem>
                    </SelectContent>
                  </Select>
                </div>

                {/* Launch Hook */}
                <div className="space-y-2">
                  <Label htmlFor="launch-hook">
                    {t("createProfile.launchHook.label")}
                  </Label>
                  <Input
                    id="launch-hook"
                    value={launchHook}
                    onChange={(e) => setLaunchHook(e.target.value)}
                    placeholder={t("createProfile.launchHook.placeholder")}
                    disabled={isCreating}
                  />
                </div>

                {/* Extension Group */}
                {extensionGroups.length > 0 && (
                  <div className="space-y-2">
                    <Label>{t("extensions.extensionGroup")}</Label>
                    <Select
                      value={selectedExtensionGroupId ?? "none"}
                      onValueChange={(val) =>
                        setSelectedExtensionGroupId(
                          val === "none" ? undefined : val,
                        )
                      }
                    >
                      <SelectTrigger>
                        <SelectValue
                          placeholder={t("profileInfo.values.none")}
                        />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="none">
                          {t("profileInfo.values.none")}
                        </SelectItem>
                        {extensionGroups.map((g) => (
                          <SelectItem key={g.id} value={g.id}>
                            {g.name} ({g.extension_ids.length})
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </div>
                )}
              </div>
            )}

            {/* ── STEP 3: Review ── */}
            {wizardStep === 3 && (
              <div className="space-y-6 py-4">
                <div>
                  <h2 className="text-base font-semibold text-foreground">
                    {t("createProfile.wizard.step3.review")}
                  </h2>
                  <p className="text-xs text-muted-foreground mt-1">
                    {t("createProfile.wizard.step3.reviewDescription")}
                  </p>
                </div>

                {/* Browser config forms (Step 1 overflow) */}
                {selectedBrowser === "wayfern" ? (
                  <WayfernConfigForm
                    config={wayfernConfig}
                    onConfigChange={updateWayfernConfig}
                    isCreating
                    crossOsUnlocked={crossOsUnlocked}
                    limitedMode={!crossOsUnlocked}
                    profileVersion={getBestAvailableVersion("wayfern")?.version}
                    profileBrowser="wayfern"
                  />
                ) : null}

                {/* Summary Card */}
                <div className="rounded-xl border bg-card p-4 space-y-3">
                  <h3 className="text-sm font-semibold text-foreground">
                    {t("createProfile.wizard.step3.summary")}
                  </h3>
                  <div className="space-y-2 text-xs">
                    <div className="flex justify-between">
                      <span className="text-muted-foreground">
                        {t("createProfile.wizard.step3.profileName")}
                      </span>
                      <span className="font-medium text-foreground">
                        {profileName}
                      </span>
                    </div>
                    <div className="flex justify-between">
                      <span className="text-muted-foreground">
                        {t("createProfile.wizard.step3.browser")}
                      </span>
                      <span className="flex items-center gap-1 font-medium text-foreground">
                        {renderBrowserIcon("wayfern")}
                        {t("createProfile.chromiumLabel")}
                      </span>
                    </div>
                    <div className="flex justify-between">
                      <span className="text-muted-foreground">
                        {t("createProfile.wizard.step3.proxy")}
                      </span>
                      <span className="font-medium text-foreground">
                        {step3ProxyLabel}
                      </span>
                    </div>
                    {ephemeral && (
                      <div className="flex justify-between">
                        <span className="text-muted-foreground">Mode</span>
                        <Badge variant="secondary" className="text-[10px]">
                          {t("profiles.ephemeral")}
                        </Badge>
                      </div>
                    )}
                    {enablePassword && !ephemeral && (
                      <div className="flex justify-between">
                        <span className="text-muted-foreground">
                          Protection
                        </span>
                        <Badge variant="secondary" className="text-[10px]">
                          {t("createProfile.passwordProtect.label")}
                        </Badge>
                      </div>
                    )}
                  </div>
                </div>
              </div>
            )}
          </div>
        </ScrollArea>

        {/* Footer */}
        <DialogFooter className="flex-shrink-0 pt-4 border-t mt-2 gap-2">
          {wizardStep > 1 && (
            <RippleButton variant="outline" onClick={handleBack}>
              {t("common.buttons.back")}
            </RippleButton>
          )}
          {wizardStep < 3 ? (
            <RippleButton
              onClick={handleNext}
              disabled={wizardStep === 1 && !step1Complete}
              className="ml-auto"
            >
              {t("common.buttons.next")}
            </RippleButton>
          ) : (
            <LoadingButton
              onClick={handleCreate}
              isLoading={isCreating}
              disabled={wizardStep === 1 && !step1Complete}
              className="ml-auto"
            >
              {t("common.buttons.createAndLaunch")}
            </LoadingButton>
          )}
        </DialogFooter>
      </DialogContent>

      <ProxyFormDialog
        isOpen={showProxyForm}
        onClose={() => setShowProxyForm(false)}
      />
    </Dialog>
  );
}
