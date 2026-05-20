"use client";

import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { GoPlus } from "react-icons/go";
import { LuDownload, LuUpload } from "react-icons/lu";
import { toast } from "sonner";
import { DeleteConfirmationDialog } from "@/components/delete-confirmation-dialog";
import { ProxyExportDialog } from "@/components/proxy-export-dialog";
import { ProxyFormDialog } from "@/components/proxy-form-dialog";
import { ProxyImportDialog } from "@/components/proxy-import-dialog";
import {
  AnimatedTabs,
  AnimatedTabsContent,
  AnimatedTabsList,
  AnimatedTabsTrigger,
} from "@/components/ui/animated-tabs";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { FadingScrollArea } from "@/components/ui/fading-scroll-area";
import { useProxyEvents } from "@/hooks/use-proxy-events";
import { useVpnEvents } from "@/hooks/use-vpn-events";
import { showErrorToast, showSuccessToast } from "@/lib/toast-utils";
import type { ProxyCheckResult, StoredProxy, VpnConfig } from "@/types";
import { EmptyProxies } from "./empty-proxies";
import { ProxyCard } from "./proxy-card";
import { RippleButton } from "./ui/ripple";
import { VpnCard } from "./vpn-card";
import { VpnFormDialog } from "./vpn-form-dialog";
import { VpnImportDialog } from "./vpn-import-dialog";

interface ProxyManagementDialogProps {
  isOpen: boolean;
  onClose: () => void;
  subPage?: boolean;
  /** Which tab to display first when the dialog mounts; defaults to "proxies". */
  initialTab?: "proxies" | "vpns";
}

export function ProxyManagementDialog({
  isOpen,
  onClose,
  subPage,
  initialTab = "proxies",
}: ProxyManagementDialogProps) {
  const { t } = useTranslation();
  // Proxy state
  const [showProxyForm, setShowProxyForm] = useState(false);
  const [showImportDialog, setShowImportDialog] = useState(false);
  const [showExportDialog, setShowExportDialog] = useState(false);
  const [editingProxy, setEditingProxy] = useState<StoredProxy | null>(null);
  const [proxyToDelete, setProxyToDelete] = useState<StoredProxy | null>(null);
  const [isDeleting, setIsDeleting] = useState(false);
  const [checkingProxyId, setCheckingProxyId] = useState<string | null>(null);
  const [proxyCheckResults, setProxyCheckResults] = useState<
    Record<string, ProxyCheckResult>
  >({});
  const [_proxySyncStatus, setProxySyncStatus] = useState<
    Record<string, string>
  >({});
  const [_proxySyncErrors, setProxySyncErrors] = useState<
    Record<string, string>
  >({});
  const [proxyInUse, setProxyInUse] = useState<Record<string, boolean>>({});
  const [isTogglingProxySync, setIsTogglingProxySync] = useState<
    Record<string, boolean>
  >({});

  // VPN state
  const [showVpnForm, setShowVpnForm] = useState(false);
  const [showVpnImportDialog, setShowVpnImportDialog] = useState(false);
  const [editingVpn, setEditingVpn] = useState<VpnConfig | null>(null);
  const [vpnToDelete, setVpnToDelete] = useState<VpnConfig | null>(null);
  const [isDeletingVpn, setIsDeletingVpn] = useState(false);
  const [checkingVpnId, setCheckingVpnId] = useState<string | null>(null);
  const [_vpnSyncStatus, setVpnSyncStatus] = useState<Record<string, string>>(
    {},
  );
  const [_vpnSyncErrors, setVpnSyncErrors] = useState<Record<string, string>>(
    {},
  );
  const [vpnInUse, setVpnInUse] = useState<Record<string, boolean>>({});
  const [isTogglingVpnSync, setIsTogglingVpnSync] = useState<
    Record<string, boolean>
  >({});

  // Track the active tab so we can scope actions to the currently visible list
  const [activeTab, setActiveTab] = useState<"proxies" | "vpns">(initialTab);

  const { storedProxies: rawProxies, proxyUsage, isLoading } = useProxyEvents();
  const { vpnConfigs, vpnUsage, isLoading: isLoadingVpns } = useVpnEvents();

  // Filter out cloud-managed and cloud-derived proxies (cloud proxies are
  // deprecated).
  const storedProxies = useMemo(
    () =>
      rawProxies
        .filter((p) => !p.is_cloud_managed && !p.is_cloud_derived)
        .sort((a, b) =>
          a.name.toLowerCase().localeCompare(b.name.toLowerCase()),
        ),
    [rawProxies],
  );

  // Listen for proxy sync status events
  useEffect(() => {
    let unlisten: (() => void) | undefined;

    const setupListener = async () => {
      unlisten = await listen<{ id: string; status: string; error?: string }>(
        "proxy-sync-status",
        (event) => {
          const { id, status, error } = event.payload;
          setProxySyncStatus((prev) => ({ ...prev, [id]: status }));
          if (error) {
            setProxySyncErrors((prev) => ({ ...prev, [id]: error }));
          }
        },
      );
    };

    void setupListener();
    return () => {
      unlisten?.();
    };
  }, []);

  // Listen for VPN sync status events
  useEffect(() => {
    let unlisten: (() => void) | undefined;

    const setupListener = async () => {
      unlisten = await listen<{ id: string; status: string; error?: string }>(
        "vpn-sync-status",
        (event) => {
          const { id, status, error } = event.payload;
          setVpnSyncStatus((prev) => ({ ...prev, [id]: status }));
          if (error) {
            setVpnSyncErrors((prev) => ({ ...prev, [id]: error }));
          }
        },
      );
    };

    void setupListener();
    return () => {
      unlisten?.();
    };
  }, []);

  // Load cached check results on mount and when proxies change
  useEffect(() => {
    const loadCachedResults = async () => {
      const results: Record<string, ProxyCheckResult> = {};
      const inUse: Record<string, boolean> = {};
      for (const proxy of storedProxies) {
        try {
          const cached = await invoke<ProxyCheckResult | null>(
            "get_cached_proxy_check",
            { proxyId: proxy.id },
          );
          if (cached) {
            results[proxy.id] = cached;
          }

          const inUseBySynced = await invoke<boolean>(
            "is_proxy_in_use_by_synced_profile",
            { proxyId: proxy.id },
          );
          inUse[proxy.id] = inUseBySynced;
        } catch (_error) {
          // Ignore errors
        }
      }
      setProxyCheckResults(results);
      setProxyInUse(inUse);
    };
    if (storedProxies.length > 0) {
      void loadCachedResults();
    }
  }, [storedProxies]);

  // Load VPN in-use status
  useEffect(() => {
    const loadVpnInUse = async () => {
      const inUse: Record<string, boolean> = {};
      for (const vpn of vpnConfigs) {
        try {
          const inUseBySynced = await invoke<boolean>(
            "is_vpn_in_use_by_synced_profile",
            { vpnId: vpn.id },
          );
          inUse[vpn.id] = inUseBySynced;
        } catch (_error) {
          // Ignore errors
        }
      }
      setVpnInUse(inUse);
    };
    if (vpnConfigs.length > 0) {
      void loadVpnInUse();
    }
  }, [vpnConfigs]);

  // Proxy handlers
  const handleDeleteProxy = useCallback((proxy: StoredProxy) => {
    setProxyToDelete(proxy);
  }, []);

  const handleConfirmDelete = useCallback(async () => {
    if (!proxyToDelete) return;
    setIsDeleting(true);
    try {
      await invoke("delete_stored_proxy", { proxyId: proxyToDelete.id });
      toast.success(t("proxies.management.deleteSuccess"));
      await emit("stored-proxies-changed");
    } catch (error) {
      console.error("Failed to delete proxy:", error);
      toast.error(t("proxies.management.deleteFailed"));
    } finally {
      setIsDeleting(false);
      setProxyToDelete(null);
    }
  }, [proxyToDelete, t]);

  const handleCreateProxy = useCallback(() => {
    setEditingProxy(null);
    setShowProxyForm(true);
  }, []);

  const handleEditProxy = useCallback((proxy: StoredProxy) => {
    setEditingProxy(proxy);
    setShowProxyForm(true);
  }, []);

  const handleProxyFormClose = useCallback(() => {
    setShowProxyForm(false);
    setEditingProxy(null);
  }, []);

  const handleToggleProxySync = useCallback(
    async (proxy: StoredProxy) => {
      setIsTogglingProxySync((prev) => ({ ...prev, [proxy.id]: true }));
      try {
        await invoke("set_proxy_sync_enabled", {
          proxyId: proxy.id,
          enabled: !proxy.sync_enabled,
        });
        showSuccessToast(
          proxy.sync_enabled
            ? t("proxies.management.syncDisabled")
            : t("proxies.management.syncEnabled"),
        );
        await emit("stored-proxies-changed");
      } catch (error) {
        console.error("Failed to toggle sync:", error);
        showErrorToast(
          error instanceof Error
            ? error.message
            : t("proxies.management.updateSyncFailed"),
        );
      } finally {
        setIsTogglingProxySync((prev) => ({ ...prev, [proxy.id]: false }));
      }
    },
    [t],
  );

  const handleProxyCheckComplete = useCallback(
    (proxyId: string, result: ProxyCheckResult) => {
      setProxyCheckResults((prev) => ({ ...prev, [proxyId]: result }));
    },
    [],
  );

  const handleProxyCheckFailed = useCallback(
    (proxyId: string, result: ProxyCheckResult) => {
      setProxyCheckResults((prev) => ({ ...prev, [proxyId]: result }));
    },
    [],
  );

  // VPN handlers
  const handleDeleteVpn = useCallback((vpn: VpnConfig) => {
    setVpnToDelete(vpn);
  }, []);

  const handleConfirmDeleteVpn = useCallback(async () => {
    if (!vpnToDelete) return;
    setIsDeletingVpn(true);
    try {
      await invoke("delete_vpn_config", { vpnId: vpnToDelete.id });
      toast.success(t("vpns.management.deleteSuccess"));
      await emit("vpn-configs-changed");
    } catch (error) {
      console.error("Failed to delete VPN:", error);
      toast.error(t("vpns.management.deleteFailed"));
    } finally {
      setIsDeletingVpn(false);
      setVpnToDelete(null);
    }
  }, [vpnToDelete, t]);

  const handleCreateVpn = useCallback(() => {
    setEditingVpn(null);
    setShowVpnForm(true);
  }, []);

  const handleEditVpn = useCallback((vpn: VpnConfig) => {
    setEditingVpn(vpn);
    setShowVpnForm(true);
  }, []);

  const handleVpnFormClose = useCallback(() => {
    setShowVpnForm(false);
    setEditingVpn(null);
  }, []);

  const handleToggleVpnSync = useCallback(
    async (vpn: VpnConfig) => {
      setIsTogglingVpnSync((prev) => ({ ...prev, [vpn.id]: true }));
      try {
        await invoke("set_vpn_sync_enabled", {
          vpnId: vpn.id,
          enabled: !vpn.sync_enabled,
        });
        showSuccessToast(
          vpn.sync_enabled
            ? t("proxies.management.syncDisabled")
            : t("proxies.management.syncEnabled"),
        );
        await emit("vpn-configs-changed");
      } catch (error) {
        console.error("Failed to toggle VPN sync:", error);
        showErrorToast(
          error instanceof Error
            ? error.message
            : t("proxies.management.updateSyncFailed"),
        );
      } finally {
        setIsTogglingVpnSync((prev) => ({ ...prev, [vpn.id]: false }));
      }
    },
    [t],
  );

  return (
    <>
      <Dialog open={isOpen} onOpenChange={onClose} subPage={subPage}>
        <DialogContent className="max-w-[min(95vw,1600px)] max-h-[90vh] flex flex-col">
          {!subPage && (
            <DialogHeader>
              <DialogTitle>{t("proxies.management.title")}</DialogTitle>
              <DialogDescription>
                {t("proxies.management.description")}
              </DialogDescription>
            </DialogHeader>
          )}

          <AnimatedTabs
            key={initialTab}
            defaultValue={initialTab}
            onValueChange={(v) => setActiveTab(v as "proxies" | "vpns")}
            className="flex-1 min-h-0 flex flex-col"
          >
            <div className="flex items-center justify-between gap-3 shrink-0">
              <AnimatedTabsList>
                <AnimatedTabsTrigger value="proxies">
                  <span>{t("proxies.management.tabProxies")}</span>
                  <span className="text-xs text-muted-foreground tabular-nums">
                    {storedProxies.length}
                  </span>
                </AnimatedTabsTrigger>
                <AnimatedTabsTrigger value="vpns">
                  <span>{t("proxies.management.tabVpns")}</span>
                  <span className="text-xs text-muted-foreground tabular-nums">
                    {vpnConfigs.length}
                  </span>
                </AnimatedTabsTrigger>
              </AnimatedTabsList>
              <div className="flex items-center gap-2">
                {activeTab === "proxies" && (
                  <>
                    <RippleButton
                      size="sm"
                      variant="outline"
                      onClick={() => {
                        setShowImportDialog(true);
                      }}
                      className="flex gap-2 items-center"
                    >
                      <LuUpload className="size-4" />
                      {t("common.buttons.import")}
                    </RippleButton>
                    <RippleButton
                      size="sm"
                      variant="outline"
                      onClick={() => {
                        setShowExportDialog(true);
                      }}
                      className="flex gap-2 items-center"
                      disabled={storedProxies.length === 0}
                    >
                      <LuDownload className="size-4" />
                      {t("common.buttons.export")}
                    </RippleButton>
                    <RippleButton
                      size="sm"
                      onClick={handleCreateProxy}
                      className="flex gap-2 items-center"
                    >
                      <GoPlus className="size-4" />
                      {t("proxies.management.newProxy")}
                    </RippleButton>
                  </>
                )}
                {activeTab === "vpns" && (
                  <>
                    <RippleButton
                      size="sm"
                      variant="outline"
                      onClick={() => {
                        setShowVpnImportDialog(true);
                      }}
                      className="flex gap-2 items-center"
                    >
                      <LuUpload className="size-4" />
                      {t("common.buttons.import")}
                    </RippleButton>
                    <RippleButton
                      size="sm"
                      onClick={handleCreateVpn}
                      className="flex gap-2 items-center"
                    >
                      <GoPlus className="size-4" />
                      {t("proxies.management.newVpn")}
                    </RippleButton>
                  </>
                )}
              </div>
            </div>

            <AnimatedTabsContent
              value="proxies"
              className="mt-4 flex-1 min-h-0 data-[state=active]:flex flex-col"
            >
              <div className="flex flex-col gap-4 flex-1 min-h-0">
                {isLoading ? (
                  <div className="flex items-center justify-center py-16 text-sm text-muted-foreground">
                    {t("proxies.management.loading")}
                  </div>
                ) : storedProxies.length === 0 ? (
                  <EmptyProxies
                    type="proxies"
                    onCreate={handleCreateProxy}
                    onImport={() => {
                      setShowImportDialog(true);
                    }}
                  />
                ) : (
                  <FadingScrollArea
                    className="flex-1 min-h-0"
                    style={
                      {
                        "--scroll-fade-top-offset": "32px",
                      } as React.CSSProperties
                    }
                  >
                    <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                      {storedProxies.map((proxy) => (
                        <ProxyCard
                          key={proxy.id}
                          proxy={proxy}
                          usage={proxyUsage[proxy.id] ?? 0}
                          locked={proxyInUse[proxy.id] ?? false}
                          isTogglingSync={
                            isTogglingProxySync[proxy.id] ?? false
                          }
                          syncEnabled={proxy.sync_enabled ?? false}
                          checkingProfileId={checkingProxyId}
                          setCheckingProfileId={setCheckingProxyId}
                          cachedResult={proxyCheckResults[proxy.id]}
                          onEdit={handleEditProxy}
                          onDelete={handleDeleteProxy}
                          onToggleSync={handleToggleProxySync}
                          onCheckComplete={(result) => {
                            handleProxyCheckComplete(proxy.id, result);
                          }}
                          onCheckFailed={(result) => {
                            handleProxyCheckFailed(proxy.id, result);
                          }}
                        />
                      ))}
                    </div>
                  </FadingScrollArea>
                )}
              </div>
            </AnimatedTabsContent>

            <AnimatedTabsContent
              value="vpns"
              className="mt-4 flex-1 min-h-0 data-[state=active]:flex flex-col"
            >
              <div className="flex flex-col gap-4 flex-1 min-h-0">
                {isLoadingVpns ? (
                  <div className="flex items-center justify-center py-16 text-sm text-muted-foreground">
                    {t("vpns.management.loading")}
                  </div>
                ) : vpnConfigs.length === 0 ? (
                  <EmptyProxies
                    type="vpns"
                    onCreate={handleCreateVpn}
                    onImport={() => {
                      setShowVpnImportDialog(true);
                    }}
                  />
                ) : (
                  <FadingScrollArea
                    className="flex-1 min-h-0"
                    style={
                      {
                        "--scroll-fade-top-offset": "32px",
                      } as React.CSSProperties
                    }
                  >
                    <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                      {vpnConfigs.map((vpn) => (
                        <VpnCard
                          key={vpn.id}
                          vpn={vpn}
                          usage={vpnUsage[vpn.id] ?? 0}
                          locked={vpnInUse[vpn.id] ?? false}
                          isTogglingSync={isTogglingVpnSync[vpn.id] ?? false}
                          syncEnabled={vpn.sync_enabled ?? false}
                          checkingVpnId={checkingVpnId}
                          setCheckingVpnId={setCheckingVpnId}
                          onEdit={handleEditVpn}
                          onDelete={handleDeleteVpn}
                          onToggleSync={handleToggleVpnSync}
                        />
                      ))}
                    </div>
                  </FadingScrollArea>
                )}
              </div>
            </AnimatedTabsContent>
          </AnimatedTabs>

          {!subPage && (
            <DialogFooter>
              <RippleButton variant="outline" onClick={onClose}>
                {t("common.buttons.close")}
              </RippleButton>
            </DialogFooter>
          )}
        </DialogContent>
      </Dialog>

      <ProxyFormDialog
        isOpen={showProxyForm}
        onClose={handleProxyFormClose}
        editingProxy={editingProxy}
      />
      <DeleteConfirmationDialog
        isOpen={proxyToDelete !== null}
        onClose={() => {
          setProxyToDelete(null);
        }}
        onConfirm={handleConfirmDelete}
        title={t("proxies.management.deleteTitle")}
        description={t("proxies.management.deleteDescription", {
          name: proxyToDelete?.name ?? "",
        })}
        confirmButtonText={t("common.buttons.delete")}
        isLoading={isDeleting}
      />
      <ProxyImportDialog
        isOpen={showImportDialog}
        onClose={() => {
          setShowImportDialog(false);
        }}
      />
      <ProxyExportDialog
        isOpen={showExportDialog}
        onClose={() => {
          setShowExportDialog(false);
        }}
      />
      <VpnFormDialog
        isOpen={showVpnForm}
        onClose={handleVpnFormClose}
        editingVpn={editingVpn}
      />
      <DeleteConfirmationDialog
        isOpen={vpnToDelete !== null}
        onClose={() => {
          setVpnToDelete(null);
        }}
        onConfirm={handleConfirmDeleteVpn}
        title={t("vpns.management.deleteTitle")}
        description={t("vpns.management.deleteDescription", {
          name: vpnToDelete?.name ?? "",
        })}
        confirmButtonText={t("common.buttons.delete")}
        isLoading={isDeletingVpn}
      />
      <VpnImportDialog
        isOpen={showVpnImportDialog}
        onClose={() => {
          setShowVpnImportDialog(false);
        }}
      />
    </>
  );
}
