"use client";

import { useTranslation } from "react-i18next";
import {
  LuEllipsisVertical,
  LuPencil,
  LuRefreshCw,
  LuShield,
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
import type { VpnConfig } from "@/types";
import { VpnCheckButton } from "./vpn-check-button";

interface VpnCardProps {
  vpn: VpnConfig;
  usage: number;
  locked: boolean;
  isTogglingSync: boolean;
  syncEnabled: boolean;
  checkingVpnId: string | null;
  setCheckingVpnId: (id: string | null) => void;
  onEdit: (vpn: VpnConfig) => void;
  onDelete: (vpn: VpnConfig) => void;
  onToggleSync: (vpn: VpnConfig) => void;
}

function getSyncDotColor(syncEnabled: boolean, locked: boolean): string {
  if (syncEnabled) {
    return locked ? "bg-warning" : "bg-success";
  }
  return "bg-muted-foreground";
}

export function VpnCard({
  vpn,
  usage,
  locked,
  isTogglingSync,
  syncEnabled,
  checkingVpnId,
  setCheckingVpnId,
  onEdit,
  onDelete,
  onToggleSync,
}: VpnCardProps) {
  const { t } = useTranslation();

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
            onEdit(vpn);
          }}
        >
          <LuEllipsisVertical className="size-4 text-muted-foreground" />
        </Button>
      </div>

      <div className="flex items-start gap-3 mb-4">
        <div className="p-2.5 bg-primary/10 text-primary rounded-xl">
          <LuShield className="size-5" />
        </div>
        <div className="flex-1 min-w-0">
          <div className="flex items-center gap-2 mb-1">
            <h3 className="text-base font-semibold text-foreground truncate">
              {vpn.name}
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
                <p>
                  {syncEnabled
                    ? t("syncTooltips.synced")
                    : t("syncTooltips.notSynced")}
                </p>
              </TooltipContent>
            </Tooltip>
          </div>
          <Badge
            variant="secondary"
            className="text-[10px] px-2 py-0.5 font-bold uppercase tracking-tight"
          >
            {vpn.vpn_type === "WireGuard" ? "WG" : vpn.vpn_type}
          </Badge>
        </div>
      </div>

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
                onCheckedChange={() => onToggleSync(vpn)}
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
        <VpnCheckButton
          vpnId={vpn.id}
          vpnName={vpn.name}
          checkingVpnId={checkingVpnId}
          setCheckingVpnId={setCheckingVpnId}
        />
        <Button
          variant="ghost"
          size="sm"
          className="flex-1"
          onClick={() => onEdit(vpn)}
        >
          <LuPencil className="size-4 mr-1.5" />
          {t("vpns.management.editVpn")}
        </Button>
        <Button
          variant="ghost"
          size="icon"
          className="size-8"
          onClick={() => onDelete(vpn)}
          disabled={usage > 0}
        >
          <LuTrash2 className="size-4 text-destructive" />
        </Button>
      </div>
    </div>
  );
}
