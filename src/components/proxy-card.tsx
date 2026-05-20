"use client";

import { useTranslation } from "react-i18next";
import {
  LuEllipsisVertical,
  LuGlobe,
  LuPencil,
  LuRefreshCw,
  LuTrash2,
} from "react-icons/lu";
import { AnimatedSwitch } from "@/components/ui/animated-switch";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";
import type { ProxyCheckResult, StoredProxy } from "@/types";
import { ProxyCheckButton } from "./proxy-check-button";

interface ProxyCardProps {
  proxy: StoredProxy;
  usage: number;
  locked: boolean;
  isTogglingSync: boolean;
  syncEnabled: boolean;
  checkingProfileId: string | null;
  setCheckingProfileId: (id: string | null) => void;
  cachedResult?: ProxyCheckResult;
  onEdit: (proxy: StoredProxy) => void;
  onDelete: (proxy: StoredProxy) => void;
  onToggleSync: (proxy: StoredProxy) => void;
  onCheckComplete: (result: ProxyCheckResult) => void;
  onCheckFailed: (result: ProxyCheckResult) => void;
}

function getSyncDotColor(syncEnabled: boolean, locked: boolean): string {
  if (syncEnabled) {
    return locked ? "bg-warning" : "bg-success";
  }
  return "bg-muted-foreground";
}

function getSyncDotTooltip(
  syncEnabled: boolean,
  locked: boolean,
  t: (key: string) => string,
): string {
  if (locked) {
    return t("syncTooltips.lockedInUse");
  }
  return syncEnabled ? t("syncTooltips.synced") : t("syncTooltips.notSynced");
}

export function ProxyCard({
  proxy,
  usage,
  locked,
  isTogglingSync,
  syncEnabled,
  checkingProfileId,
  setCheckingProfileId,
  cachedResult,
  onEdit,
  onDelete,
  onToggleSync,
  onCheckComplete,
  onCheckFailed,
}: ProxyCardProps) {
  const { t } = useTranslation();

  const locationParts = [
    proxy.geo_country,
    proxy.geo_region,
    proxy.geo_city,
    proxy.geo_isp,
  ].filter(Boolean);

  const locationText =
    locationParts.length > 0 ? locationParts.join(" · ") : null;
  const protocolType = proxy.proxy_settings.proxy_type?.toUpperCase() ?? "HTTP";

  return (
    <div
      className={cn(
        "bg-card border border-border/30 rounded-2xl p-5 transition-all group relative overflow-hidden",
        "shadow-[0px_4px_12px_rgba(0,0,0,0.03)] hover:shadow-[0px_8px_24px_rgba(0,0,0,0.06)]",
      )}
    >
      <div className="absolute top-0 right-0 p-3 opacity-0 group-hover:opacity-100 transition-opacity z-10">
        <Button
          variant="ghost"
          size="icon"
          className="size-7 rounded-lg"
          onClick={(e) => {
            e.stopPropagation();
            onEdit(proxy);
          }}
        >
          <LuEllipsisVertical className="size-4 text-muted-foreground" />
        </Button>
      </div>

      <div className="flex items-start gap-3 mb-4">
        <div className="p-2.5 bg-primary/10 text-primary rounded-xl">
          <LuGlobe className="size-5" />
        </div>
        <div className="flex-1 min-w-0">
          <div className="flex items-center gap-2 mb-1">
            <h3 className="text-base font-semibold text-foreground truncate">
              {proxy.name}
            </h3>
            <Tooltip>
              <TooltipTrigger asChild>
                <div
                  className={cn(
                    "size-2 rounded-full shrink-0",
                    getSyncDotColor(syncEnabled, locked),
                  )}
                />
              </TooltipTrigger>
              <TooltipContent>
                <p>{getSyncDotTooltip(syncEnabled, locked, t)}</p>
              </TooltipContent>
            </Tooltip>
          </div>
          <Badge
            variant="secondary"
            className="text-[10px] px-2 py-0.5 font-bold uppercase tracking-tight"
          >
            {protocolType}
          </Badge>
        </div>
      </div>

      {locationText && (
        <p className="text-sm text-muted-foreground mb-3 truncate">
          {locationText}
        </p>
      )}

      <div className="flex items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <Badge variant="outline" className="text-xs">
            {t("proxies.management.usage")}: {usage}
          </Badge>
          {syncEnabled && (
            <Tooltip>
              <TooltipTrigger asChild>
                <span className="inline-flex items-center">
                  <LuRefreshCw className="size-3 text-success" />
                </span>
              </TooltipTrigger>
              <TooltipContent>
                <p>{t("proxies.management.syncCol")}</p>
              </TooltipContent>
            </Tooltip>
          )}
        </div>
        <Tooltip>
          <TooltipTrigger asChild>
            <span className="inline-flex items-center">
              <AnimatedSwitch
                checked={syncEnabled}
                onCheckedChange={() => onToggleSync(proxy)}
                disabled={isTogglingSync || locked}
              />
            </span>
          </TooltipTrigger>
          <TooltipContent>
            {locked ? (
              <p>{t("syncTooltips.lockedInUse")}</p>
            ) : (
              <p>
                {syncEnabled
                  ? t("syncTooltips.disable")
                  : t("syncTooltips.enable")}
              </p>
            )}
          </TooltipContent>
        </Tooltip>
      </div>

      <div className="flex gap-2 mt-4 pt-4 border-t border-border/30">
        <ProxyCheckButton
          proxy={proxy}
          profileId={proxy.id}
          checkingProfileId={checkingProfileId}
          cachedResult={cachedResult}
          setCheckingProfileId={setCheckingProfileId}
          onCheckComplete={onCheckComplete}
          onCheckFailed={onCheckFailed}
        />
        <Button
          variant="ghost"
          size="sm"
          className="flex-1"
          onClick={() => onEdit(proxy)}
        >
          <LuPencil className="size-4 mr-1.5" />
          {t("proxies.management.editProxy")}
        </Button>
        <Button
          variant="ghost"
          size="icon"
          className="size-8"
          onClick={() => onDelete(proxy)}
          disabled={usage > 0}
        >
          <LuTrash2 className="size-4 text-destructive" />
        </Button>
      </div>
    </div>
  );
}
