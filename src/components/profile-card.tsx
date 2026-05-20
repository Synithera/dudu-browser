"use client";

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  LuEllipsisVertical,
  LuGlobe,
  LuInfo,
  LuPlay,
  LuSquare,
  LuTag,
  LuTimer,
} from "react-icons/lu";
import { getBrowserDisplayName, getProfileIcon } from "@/lib/browser-utils";
import { cn } from "@/lib/utils";
import type { BrowserProfile } from "@/types";
import { Badge } from "./ui/badge";
import { Button } from "./ui/button";

interface ProfileCardProps {
  profile: BrowserProfile;
  runningProfiles: Set<string>;
  onLaunch: (profile: BrowserProfile) => void;
  onKill: (profile: BrowserProfile) => void;
  onInfo: (profile: BrowserProfile) => void;
  onConfigure: (profile: BrowserProfile) => void;
}

function getProxyStatus(profile: BrowserProfile): {
  label: string;
  dotColor: string;
  show: boolean;
} {
  if (profile.proxy_id) {
    return {
      label: "profileCard.proxyActive",
      dotColor: "bg-success",
      show: true,
    };
  }
  return { label: "", dotColor: "", show: false };
}

export function ProfileCard({
  profile,
  runningProfiles,
  onLaunch,
  onKill,
  onInfo,
  onConfigure,
}: ProfileCardProps) {
  const { t } = useTranslation();
  const [isClient, setIsClient] = useState(false);
  const isRunning = isClient && runningProfiles.has(profile.id);

  useEffect(() => {
    setIsClient(true);
  }, []);

  const BrowserIcon = getProfileIcon(profile);
  const browserName = getBrowserDisplayName(profile.browser);
  const proxyStatus = getProxyStatus(profile);
  const launchTime = profile.last_launch
    ? new Date(profile.last_launch * 1000).toLocaleString()
    : null;
  const tags = profile.tags ?? [];
  const visibleTags = tags.slice(0, 2);
  const extraTags = Math.max(0, tags.length - visibleTags.length);
  const releaseType = profile.release_type?.toLowerCase() ?? "";

  return (
    <div
      className={cn(
        "group relative flex min-h-[200px] max-h-[250px] flex-col overflow-hidden rounded-3xl border border-border/40 bg-card/95 p-4 transition-all",
        "shadow-[0px_4px_12px_rgba(0,0,0,0.03)] hover:-translate-y-0.5 hover:shadow-[0px_10px_28px_rgba(0,0,0,0.08)]",
        isRunning &&
          "border-success/40 shadow-[0px_10px_28px_rgba(0,0,0,0.08)]",
      )}
    >
      <div className="absolute inset-x-0 top-0 h-1 bg-gradient-to-r from-primary/70 via-accent/70 to-success/70" />

      <div className="absolute top-0 right-0 p-3 opacity-0 transition-opacity group-hover:opacity-100 z-10">
        <Button
          variant="ghost"
          size="icon"
          className="size-8 rounded-lg"
          onClick={(e) => {
            e.stopPropagation();
            onConfigure(profile);
          }}
        >
          <LuEllipsisVertical className="size-4 text-muted-foreground" />
        </Button>
      </div>

      <div className="flex items-start gap-4">
        <div
          className={cn(
            "relative flex size-12 shrink-0 items-center justify-center rounded-2xl bg-primary/10 text-primary shadow-sm",
            isRunning && "ring-2 ring-success/15",
          )}
        >
          <BrowserIcon className="size-7" />
          <div
            className={cn(
              "absolute -right-1 -bottom-1 size-3 rounded-full border-2 border-card",
              isRunning ? "bg-success" : "bg-muted-foreground",
              isRunning && "animate-pulse",
            )}
          />
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex items-start justify-between gap-3">
            <div className="min-w-0">
              <h3 className="truncate text-base font-semibold leading-tight text-foreground">
                {profile.name}
              </h3>
              <div className="mt-1 flex items-center gap-2 text-xs text-muted-foreground">
                <span className="inline-flex items-center gap-1.5">
                  <LuGlobe className="size-3.5" />
                  <span className="truncate">
                    {browserName} {profile.version}
                  </span>
                </span>
                {releaseType && (
                  <span className="rounded-full bg-muted px-2 py-0.5 font-medium uppercase tracking-[0.16em] text-muted-foreground">
                    {releaseType}
                  </span>
                )}
              </div>
            </div>
            {proxyStatus.show && (
              <div className="flex shrink-0 items-center gap-1.5 rounded-full bg-success/10 px-2.5 py-1 text-[10px] font-bold uppercase tracking-[0.16em] text-success">
                <div
                  className={cn(
                    "size-2 rounded-full",
                    proxyStatus.dotColor,
                    isRunning && "animate-pulse",
                  )}
                />
                {t(proxyStatus.label)}
              </div>
            )}
          </div>

          {(profile.note || launchTime || tags.length > 0) && (
            <div className="mt-3 space-y-2.5">
              {profile.note && (
                <p className="line-clamp-1 text-sm leading-5 text-muted-foreground">
                  {profile.note}
                </p>
              )}

              <div className="flex flex-wrap gap-2">
                {proxyStatus.show ? null : (
                  <Badge
                    variant="outline"
                    className="rounded-full border-border/70 bg-muted/40 px-2.5 py-1 text-[11px] font-medium text-muted-foreground"
                  >
                    <span className="inline-flex items-center gap-1.5">
                      <div className="size-2 rounded-full bg-muted-foreground/70" />
                      {t("profileCard.noProxy")}
                    </span>
                  </Badge>
                )}

                {tags.length > 0 ? (
                  <>
                    {visibleTags.map((tag) => (
                      <Badge
                        key={tag}
                        variant="secondary"
                        className="rounded-full px-2.5 py-1 text-[11px] font-medium"
                      >
                        <LuTag className="mr-1 size-3" />
                        <span className="max-w-[10rem] truncate">{tag}</span>
                      </Badge>
                    ))}
                    {extraTags > 0 && (
                      <Badge
                        variant="outline"
                        className="rounded-full px-2.5 py-1 text-[11px] font-medium"
                      >
                        +{extraTags}
                      </Badge>
                    )}
                  </>
                ) : (
                  <Badge
                    variant="outline"
                    className="rounded-full border-border/70 px-2.5 py-1 text-[11px] font-medium text-muted-foreground"
                  >
                    <LuTag className="mr-1 size-3" />
                    {t("profileCard.noTags")}
                  </Badge>
                )}

                {launchTime && (
                  <Badge
                    variant="outline"
                    className="rounded-full border-border/70 px-2.5 py-1 text-[11px] font-medium text-muted-foreground"
                  >
                    <LuTimer className="mr-1 size-3" />
                    {launchTime}
                  </Badge>
                )}
              </div>
            </div>
          )}
        </div>
      </div>

      <div className="mt-auto flex gap-2 pt-4">
        {isRunning ? (
          <Button
            variant="destructive"
            size="sm"
            className="h-10 flex-1 rounded-xl text-sm font-semibold"
            onClick={(e) => {
              e.stopPropagation();
              onKill(profile);
            }}
          >
            <LuSquare className="size-4 mr-1.5" />
            {t("profileCard.stop")}
          </Button>
        ) : (
          <Button
            variant="default"
            size="sm"
            className="h-10 flex-1 rounded-xl bg-accent text-accent-foreground text-sm font-semibold hover:brightness-95"
            onClick={(e) => {
              e.stopPropagation();
              onLaunch(profile);
            }}
          >
            <LuPlay className="size-4 mr-1.5" />
            {t("profileCard.run")}
          </Button>
        )}
        <Button
          variant="ghost"
          size="icon"
          className="size-10 rounded-xl border border-border/60 bg-muted/40 text-muted-foreground hover:bg-muted/70"
          onClick={(e) => {
            e.stopPropagation();
            onInfo(profile);
          }}
        >
          <LuInfo className="size-4" />
        </Button>
      </div>
    </div>
  );
}
