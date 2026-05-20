"use client";

import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { FaFileArchive, FaFolder } from "react-icons/fa";
import { toast } from "sonner";
import { LoadingButton } from "@/components/loading-button";
import { SharedCamoufoxConfigForm } from "@/components/shared-camoufox-config-form";
import { Alert, AlertDescription } from "@/components/ui/alert";
import {
  AnimatedTabs,
  AnimatedTabsContent,
  AnimatedTabsList,
  AnimatedTabsTrigger,
} from "@/components/ui/animated-tabs";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { WayfernConfigForm } from "@/components/wayfern-config-form";
import { useBrowserSupport } from "@/hooks/use-browser-support";
import { useProxyEvents } from "@/hooks/use-proxy-events";
import { translateBackendError } from "@/lib/backend-errors";
import { getBrowserDisplayName, getBrowserIcon } from "@/lib/browser-utils";
import { cn } from "@/lib/utils";
import type {
  CamoufoxConfig,
  DetectedProfile,
  ImportProfilesResult,
  ProfileExportPreview,
  WayfernConfig,
} from "@/types";
import { RippleButton } from "./ui/ripple";

const getMappedBrowser = (browser: string): "camoufox" | "wayfern" => {
  if (["firefox", "firefox-developer", "zen"].includes(browser))
    return "camoufox";
  return "wayfern";
};

type ImportMode = "auto-detect" | "manual" | "archive";

interface ImportProfileDialogProps {
  isOpen: boolean;
  onClose: () => void;
  crossOsUnlocked?: boolean;
  subPage?: boolean;
}

export function ImportProfileDialog({
  isOpen,
  onClose,
  crossOsUnlocked,
  subPage,
}: ImportProfileDialogProps) {
  const { t } = useTranslation();
  const [detectedProfiles, setDetectedProfiles] = useState<DetectedProfile[]>(
    [],
  );
  const [isLoading, setIsLoading] = useState(false);
  const [isImporting, setIsImporting] = useState(false);
  const [importMode, setImportMode] = useState<ImportMode>("auto-detect");
  const [currentStep, setCurrentStep] = useState<"select" | "configure">(
    "select",
  );
  const [camoufoxConfig, setCamoufoxConfig] = useState<CamoufoxConfig>({});
  const [wayfernConfig, setWayfernConfig] = useState<WayfernConfig>({});
  const [selectedProxyId, setSelectedProxyId] = useState<string | undefined>();

  // Auto-detect state
  const [selectedDetectedProfile, setSelectedDetectedProfile] = useState<
    string | null
  >(null);
  const [autoDetectProfileName, setAutoDetectProfileName] = useState("");

  // Manual import state
  const [manualBrowserType, setManualBrowserType] = useState<string | null>(
    null,
  );
  const [manualProfilePath, setManualProfilePath] = useState("");
  const [manualProfileName, setManualProfileName] = useState("");

  // Dudu archive import state
  const [archivePath, setArchivePath] = useState("");
  const [archivePreview, setArchivePreview] =
    useState<ProfileExportPreview | null>(null);
  const [isInspectingArchive, setIsInspectingArchive] = useState(false);

  const { supportedBrowsers, isLoading: isLoadingSupport } =
    useBrowserSupport();
  const { storedProxies } = useProxyEvents();

  const importableBrowsers = supportedBrowsers.filter(
    (browser) => browser === "wayfern",
  );

  const loadDetectedProfiles = useCallback(async () => {
    setIsLoading(true);
    try {
      const profiles = await invoke<DetectedProfile[]>(
        "detect_existing_profiles",
      );
      setDetectedProfiles(profiles);

      if (profiles.length === 0) {
        setImportMode("manual");
      } else {
        setSelectedDetectedProfile(profiles[0].path);

        const profile = profiles[0];
        const browserName = getBrowserDisplayName(profile.browser);
        const defaultName = `Imported ${browserName} Profile`;
        setAutoDetectProfileName(defaultName);
      }
    } catch (error) {
      console.error("Failed to detect existing profiles:", error);
      toast.error(t("importProfile.detectFailed"));
    } finally {
      setIsLoading(false);
    }
  }, [t]);

  const selectedProfile = detectedProfiles.find(
    (p) => p.path === selectedDetectedProfile,
  );

  const handleBrowseFolder = async () => {
    try {
      const selected = await open({
        directory: true,
        multiple: false,
        title: t("importProfile.selectFolderTitle"),
      });

      if (selected && typeof selected === "string") {
        setManualProfilePath(selected);
      }
    } catch (error) {
      console.error("Failed to open folder dialog:", error);
      toast.error(t("importProfile.folderDialogFailed"));
    }
  };

  const inspectArchive = useCallback(
    async (path: string) => {
      setIsInspectingArchive(true);
      setArchivePreview(null);
      try {
        const preview = await invoke<ProfileExportPreview>(
          "inspect_profile_export",
          { archivePath: path },
        );
        setArchivePreview(preview);
      } catch (error) {
        console.error("Failed to inspect profile archive:", error);
        toast.error(translateBackendError(t, error));
      } finally {
        setIsInspectingArchive(false);
      }
    },
    [t],
  );

  const handleBrowseArchive = useCallback(async () => {
    try {
      const selected = await open({
        multiple: false,
        title: t("importProfile.selectArchiveTitle"),
        filters: [
          {
            name: t("importProfile.archiveZipFilter"),
            extensions: ["zip"],
          },
        ],
      });

      const selectedPath = Array.isArray(selected) ? selected[0] : selected;
      if (selectedPath && typeof selectedPath === "string") {
        setArchivePath(selectedPath);
        await inspectArchive(selectedPath);
      }
    } catch (error) {
      console.error("Failed to open archive dialog:", error);
      toast.error(t("importProfile.archiveDialogFailed"));
    }
  }, [inspectArchive, t]);

  const handleImport = useCallback(async () => {
    if (importMode === "archive") {
      if (!archivePath.trim() || !archivePreview) {
        toast.error(t("importProfile.selectArchive"));
        return;
      }

      setIsImporting(true);
      try {
        const result = await invoke<ImportProfilesResult>("import_profiles", {
          archivePath: archivePath.trim(),
        });
        toast.success(
          t("importProfile.archiveImportedSuccess", {
            count: result.imported_count,
          }),
        );
        onClose();
      } catch (error) {
        console.error("Failed to import profile archive:", error);
        toast.error(translateBackendError(t, error));
      } finally {
        setIsImporting(false);
      }
      return;
    }

    let sourcePath: string;
    let browserType: string;
    let newProfileName: string;

    if (importMode === "auto-detect") {
      if (!selectedDetectedProfile || !autoDetectProfileName.trim()) {
        toast.error(t("importProfile.selectAndName"));
        return;
      }
      const profile = detectedProfiles.find(
        (p) => p.path === selectedDetectedProfile,
      );
      if (!profile) {
        toast.error(t("importProfile.profileNotFound"));
        return;
      }
      sourcePath = profile.path;
      browserType = profile.browser;
      newProfileName = autoDetectProfileName.trim();
    } else {
      if (
        !manualBrowserType ||
        !manualProfilePath.trim() ||
        !manualProfileName.trim()
      ) {
        toast.error(t("importProfile.fillFields"));
        return;
      }
      sourcePath = manualProfilePath.trim();
      browserType = manualBrowserType;
      newProfileName = manualProfileName.trim();
    }

    const mappedBrowser =
      importMode === "auto-detect" && selectedProfile
        ? (selectedProfile.mapped_browser as "camoufox" | "wayfern")
        : getMappedBrowser(browserType);

    setIsImporting(true);
    try {
      await invoke("import_browser_profile", {
        sourcePath,
        browserType,
        newProfileName,
        proxyId: selectedProxyId ?? null,
        camoufoxConfig: mappedBrowser === "camoufox" ? camoufoxConfig : null,
        wayfernConfig: mappedBrowser === "wayfern" ? wayfernConfig : null,
      });

      toast.success(
        t("importProfile.importedSuccess", { name: newProfileName }),
      );
      onClose();
    } catch (error) {
      console.error("Failed to import profile:", error);
      const errorMessage =
        error instanceof Error ? error.message : String(error);

      if (errorMessage.includes("No downloaded versions found")) {
        const browserDisplayName = getBrowserDisplayName(browserType);
        toast.error(
          t("importProfile.notInstalled", { browser: browserDisplayName }),
          {
            duration: 8000,
          },
        );
      } else {
        toast.error(t("importProfile.importFailed", { error: errorMessage }));
      }
    } finally {
      setIsImporting(false);
    }
  }, [
    importMode,
    archivePath,
    archivePreview,
    selectedDetectedProfile,
    autoDetectProfileName,
    detectedProfiles,
    manualBrowserType,
    manualProfilePath,
    manualProfileName,
    selectedProxyId,
    camoufoxConfig,
    wayfernConfig,
    onClose,
    selectedProfile,
    t,
  ]);

  const handleClose = () => {
    setCurrentStep("select");
    setCamoufoxConfig({});
    setWayfernConfig({});
    setSelectedProxyId(undefined);
    setSelectedDetectedProfile(null);
    setAutoDetectProfileName("");
    setManualBrowserType(null);
    setManualProfilePath("");
    setManualProfileName("");
    setArchivePath("");
    setArchivePreview(null);
    setIsInspectingArchive(false);
    if (detectedProfiles.length > 0) {
      setImportMode("auto-detect");
    } else {
      setImportMode("manual");
    }
    onClose();
  };

  useEffect(() => {
    if (selectedDetectedProfile) {
      const profile = detectedProfiles.find(
        (p) => p.path === selectedDetectedProfile,
      );
      if (profile) {
        const browserName = getBrowserDisplayName(profile.browser);
        const defaultName = `Old ${browserName}`;
        setAutoDetectProfileName(defaultName);
      }
    }
  }, [selectedDetectedProfile, detectedProfiles]);

  const currentMappedBrowser = useMemo(() => {
    if (importMode === "auto-detect" && selectedProfile) {
      return selectedProfile.mapped_browser as "camoufox" | "wayfern";
    }
    if (importMode === "manual" && manualBrowserType) {
      return manualBrowserType as "camoufox" | "wayfern";
    }
    return null;
  }, [importMode, selectedProfile, manualBrowserType]);

  const canImportArchive = useMemo(
    () =>
      importMode === "archive" &&
      !!archivePath.trim() &&
      !!archivePreview &&
      archivePreview.profiles.length > 0 &&
      !isInspectingArchive,
    [importMode, archivePath, archivePreview, isInspectingArchive],
  );

  const canProceedToNext = useMemo(() => {
    if (importMode === "auto-detect") {
      return (
        !isLoading &&
        !!selectedDetectedProfile &&
        !!autoDetectProfileName.trim()
      );
    }
    return (
      !!manualBrowserType &&
      !!manualProfilePath.trim() &&
      !!manualProfileName.trim()
    );
  }, [
    importMode,
    isLoading,
    selectedDetectedProfile,
    autoDetectProfileName,
    manualBrowserType,
    manualProfilePath,
    manualProfileName,
  ]);

  useEffect(() => {
    if (isOpen) {
      void loadDetectedProfiles();
    }
  }, [isOpen, loadDetectedProfiles]);

  return (
    <Dialog open={isOpen} onOpenChange={onClose} subPage={subPage}>
      <DialogContent className="max-w-2xl max-h-[80vh] my-8 flex flex-col">
        {!subPage && (
          <DialogHeader className="flex-shrink-0">
            <DialogTitle>{t("importProfile.title")}</DialogTitle>
          </DialogHeader>
        )}

        <div className="overflow-y-auto flex-1 space-y-6 min-h-0">
          {currentStep === "select" && (
            <AnimatedTabs
              value={importMode}
              onValueChange={(v) => setImportMode(v as ImportMode)}
              className="flex flex-col gap-6"
            >
              <AnimatedTabsList>
                <AnimatedTabsTrigger value="auto-detect" disabled={isLoading}>
                  {t("importProfile.autoDetect")}
                </AnimatedTabsTrigger>
                <AnimatedTabsTrigger value="manual" disabled={isLoading}>
                  {t("importProfile.manualImport")}
                </AnimatedTabsTrigger>
                <AnimatedTabsTrigger value="archive" disabled={isLoading}>
                  {t("importProfile.archiveImport")}
                </AnimatedTabsTrigger>
              </AnimatedTabsList>

              <AnimatedTabsContent value="auto-detect">
                <div className="space-y-4">
                  <h3 className="text-lg font-medium">
                    {t("importProfile.detectedProfilesTitle")}
                  </h3>

                  {isLoading ? (
                    <div className="py-8 text-center">
                      <p className="text-muted-foreground">
                        {t("importProfile.scanning")}
                      </p>
                    </div>
                  ) : detectedProfiles.length === 0 ? (
                    <div className="py-8 text-center">
                      <p className="text-muted-foreground">
                        {t("importProfile.noneFound")}
                      </p>
                      <p className="mt-2 text-sm text-muted-foreground">
                        {t("importProfile.noneFoundHint")}
                      </p>
                    </div>
                  ) : (
                    <div className="space-y-4">
                      <div>
                        <Label
                          htmlFor="detected-profile-select"
                          className="mb-2"
                        >
                          {t("importProfile.selectProfile")}
                        </Label>
                        <Select
                          value={selectedDetectedProfile ?? undefined}
                          onValueChange={(value) => {
                            setSelectedDetectedProfile(value);
                          }}
                        >
                          <SelectTrigger id="detected-profile-select">
                            <SelectValue
                              placeholder={t(
                                "importProfile.selectProfilePlaceholder",
                              )}
                            />
                          </SelectTrigger>
                          <SelectContent>
                            {detectedProfiles.map((profile) => {
                              const IconComponent = getBrowserIcon(
                                profile.browser,
                              );
                              return (
                                <SelectItem
                                  key={profile.path}
                                  value={profile.path}
                                >
                                  <div className="flex gap-2 items-center">
                                    {IconComponent && (
                                      <IconComponent className="size-4" />
                                    )}
                                    <div className="flex flex-col">
                                      <span className="font-medium">
                                        {profile.name}
                                      </span>
                                    </div>
                                    <span className="text-xs text-muted-foreground">
                                      →{" "}
                                      {getBrowserDisplayName(
                                        profile.mapped_browser,
                                      )}
                                    </span>
                                  </div>
                                </SelectItem>
                              );
                            })}
                          </SelectContent>
                        </Select>
                      </div>

                      {selectedProfile && (
                        <div className="p-3 rounded-lg bg-muted">
                          <p className="text-sm">
                            <span className="font-medium">
                              {t("importProfile.pathLabel")}
                            </span>{" "}
                            {selectedProfile.path}
                          </p>
                          <p className="text-sm">
                            <span className="font-medium">
                              {t("importProfile.browserLabel")}
                            </span>{" "}
                            {getBrowserDisplayName(selectedProfile.browser)}
                          </p>
                        </div>
                      )}

                      <div>
                        <Label htmlFor="auto-profile-name" className="mb-2">
                          {t("importProfile.newProfileName")}
                        </Label>
                        <Input
                          id="auto-profile-name"
                          value={autoDetectProfileName}
                          onChange={(e) => {
                            setAutoDetectProfileName(e.target.value);
                          }}
                          placeholder={t(
                            "importProfile.newProfileNamePlaceholder",
                          )}
                        />
                      </div>
                    </div>
                  )}
                </div>
              </AnimatedTabsContent>

              <AnimatedTabsContent value="manual">
                <div className="space-y-4">
                  <h3 className="text-lg font-medium">
                    {t("importProfile.manualTitle")}
                  </h3>

                  <div className="space-y-4">
                    <div>
                      <Label htmlFor="manual-browser-select" className="mb-2">
                        {t("importProfile.browserType")}
                      </Label>
                      <Select
                        value={manualBrowserType ?? undefined}
                        onValueChange={(value) => {
                          setManualBrowserType(value);
                        }}
                        disabled={isLoadingSupport}
                      >
                        <SelectTrigger id="manual-browser-select">
                          <SelectValue
                            placeholder={
                              isLoadingSupport
                                ? t("importProfile.loadingBrowsers")
                                : t("importProfile.selectBrowserType")
                            }
                          />
                        </SelectTrigger>
                        <SelectContent>
                          {importableBrowsers.map((browser) => {
                            const IconComponent = getBrowserIcon(browser);
                            return (
                              <SelectItem key={browser} value={browser}>
                                <div className="flex gap-2 items-center">
                                  {IconComponent && (
                                    <IconComponent className="size-4" />
                                  )}
                                  <span>{getBrowserDisplayName(browser)}</span>
                                </div>
                              </SelectItem>
                            );
                          })}
                        </SelectContent>
                      </Select>
                    </div>

                    <div>
                      <Label htmlFor="manual-profile-path" className="mb-2">
                        {t("importProfile.profileFolderPath")}
                      </Label>
                      <div className="flex gap-2">
                        <Input
                          id="manual-profile-path"
                          value={manualProfilePath}
                          onChange={(e) => {
                            setManualProfilePath(e.target.value);
                          }}
                          placeholder={t(
                            "importProfile.profileFolderPlaceholder",
                          )}
                        />
                        <Button
                          variant="outline"
                          size="icon"
                          onClick={() => void handleBrowseFolder()}
                          title={t("importProfile.browseFolderTitle")}
                        >
                          <FaFolder className="size-4" />
                        </Button>
                      </div>
                      <p className="mt-2 whitespace-pre-line text-xs text-muted-foreground">
                        {t("importProfile.examplePaths")}
                      </p>
                    </div>

                    <div>
                      <Label htmlFor="manual-profile-name" className="mb-2">
                        {t("importProfile.newProfileName")}
                      </Label>
                      <Input
                        id="manual-profile-name"
                        value={manualProfileName}
                        onChange={(e) => {
                          setManualProfileName(e.target.value);
                        }}
                        placeholder={t(
                          "importProfile.newProfileNamePlaceholder",
                        )}
                      />
                    </div>
                  </div>
                </div>
              </AnimatedTabsContent>

              <AnimatedTabsContent value="archive">
                <div className="space-y-4">
                  <h3 className="text-lg font-medium">
                    {t("importProfile.archiveTitle")}
                  </h3>

                  <Alert>
                    <AlertDescription>
                      {t("importProfile.archivePortableNote")}
                    </AlertDescription>
                  </Alert>

                  <div>
                    <Label htmlFor="archive-path" className="mb-2">
                      {t("importProfile.archivePath")}
                    </Label>
                    <div className="flex gap-2">
                      <Input
                        id="archive-path"
                        value={archivePath}
                        readOnly
                        placeholder={t("importProfile.archivePlaceholder")}
                      />
                      <Button
                        variant="outline"
                        size="icon"
                        onClick={() => void handleBrowseArchive()}
                        title={t("importProfile.browseArchiveTitle")}
                      >
                        <FaFileArchive className="size-4" />
                      </Button>
                    </div>
                  </div>

                  {isInspectingArchive ? (
                    <div className="py-8 text-center">
                      <p className="text-muted-foreground">
                        {t("importProfile.archiveInspecting")}
                      </p>
                    </div>
                  ) : archivePreview ? (
                    <div className="space-y-3 rounded-lg bg-muted p-3">
                      <div className="flex items-center justify-between gap-3">
                        <p className="text-sm font-medium">
                          {t("importProfile.archivePreviewCount", {
                            count: archivePreview.profiles.length,
                          })}
                        </p>
                        <p className="text-xs text-muted-foreground">
                          {t("importProfile.archiveVersion", {
                            version: archivePreview.app_version,
                          })}
                        </p>
                      </div>
                      <div className="max-h-48 space-y-2 overflow-y-auto pr-1">
                        {archivePreview.profiles.map((profile) => {
                          const IconComponent = getBrowserIcon(profile.browser);
                          return (
                            <div
                              key={profile.id}
                              className="flex items-center justify-between gap-3 rounded-md bg-background/70 px-3 py-2"
                            >
                              <div className="flex min-w-0 items-center gap-2">
                                {IconComponent && (
                                  <IconComponent className="size-4 flex-shrink-0" />
                                )}
                                <div className="min-w-0">
                                  <p className="truncate text-sm font-medium">
                                    {profile.import_name}
                                  </p>
                                  {profile.name_conflict && (
                                    <p className="truncate text-xs text-muted-foreground">
                                      {t("importProfile.archiveRenamedFrom", {
                                        name: profile.name,
                                      })}
                                    </p>
                                  )}
                                </div>
                              </div>
                              <span className="flex-shrink-0 text-xs text-muted-foreground">
                                {getBrowserDisplayName(profile.browser)}
                              </span>
                            </div>
                          );
                        })}
                      </div>
                    </div>
                  ) : null}
                </div>
              </AnimatedTabsContent>
            </AnimatedTabs>
          )}

          {currentStep === "configure" && currentMappedBrowser && (
            <div className="space-y-4">
              <Alert>
                <AlertDescription>
                  {t("importProfile.importedAs", {
                    browser: getBrowserDisplayName(currentMappedBrowser),
                  })}
                </AlertDescription>
              </Alert>

              <div>
                <Label className="mb-2">
                  {t("importProfile.proxyOptional")}
                </Label>
                <Select
                  value={selectedProxyId ?? "none"}
                  onValueChange={(value) => {
                    setSelectedProxyId(value === "none" ? undefined : value);
                  }}
                >
                  <SelectTrigger>
                    <SelectValue placeholder={t("importProfile.noProxy")} />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="none">
                      {t("importProfile.noProxy")}
                    </SelectItem>
                    {storedProxies.map((proxy) => (
                      <SelectItem key={proxy.id} value={proxy.id}>
                        {proxy.name}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>

              {currentMappedBrowser === "camoufox" ? (
                <SharedCamoufoxConfigForm
                  config={camoufoxConfig}
                  onConfigChange={(key, value) => {
                    setCamoufoxConfig((prev) => ({ ...prev, [key]: value }));
                  }}
                  isCreating={true}
                  crossOsUnlocked={crossOsUnlocked}
                  limitedMode={!crossOsUnlocked}
                />
              ) : (
                <WayfernConfigForm
                  config={wayfernConfig}
                  onConfigChange={(key, value) => {
                    setWayfernConfig((prev) => ({ ...prev, [key]: value }));
                  }}
                  isCreating={true}
                  crossOsUnlocked={crossOsUnlocked}
                  limitedMode={!crossOsUnlocked}
                />
              )}
            </div>
          )}
        </div>

        <div
          className={cn(
            "flex-shrink-0 flex gap-2 items-center justify-end",
            subPage ? "pt-2 border-t border-border" : undefined,
          )}
        >
          {currentStep === "select" ? (
            <>
              {!subPage && (
                <RippleButton variant="outline" onClick={handleClose}>
                  {t("common.buttons.cancel")}
                </RippleButton>
              )}
              {importMode === "archive" ? (
                <LoadingButton
                  isLoading={isImporting}
                  disabled={!canImportArchive}
                  onClick={() => {
                    void handleImport();
                  }}
                >
                  {t("importProfile.importButton")}
                </LoadingButton>
              ) : (
                <RippleButton
                  disabled={!canProceedToNext}
                  onClick={() => {
                    setCurrentStep("configure");
                  }}
                >
                  {t("importProfile.nextButton")}
                </RippleButton>
              )}
            </>
          ) : (
            <>
              <RippleButton
                variant="outline"
                onClick={() => {
                  setCurrentStep("select");
                }}
              >
                {t("common.buttons.back")}
              </RippleButton>
              <LoadingButton
                isLoading={isImporting}
                onClick={() => {
                  void handleImport();
                }}
              >
                {t("importProfile.importButton")}
              </LoadingButton>
            </>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}
