"use client";

import { useTranslation } from "react-i18next";
import { FaDownload } from "react-icons/fa";
import { FiWifi } from "react-icons/fi";
import { LuKeyboard, LuPlug, LuSettings, LuUser } from "react-icons/lu";
import { cn } from "@/lib/utils";
import { Logo } from "./icons/logo";

export type AppPage =
  | "profiles"
  | "proxies"
  | "extensions"
  | "groups"
  | "vpns"
  | "settings"
  | "integrations"
  | "account"
  | "import"
  | "shortcuts";

interface RailNavProps {
  currentPage: AppPage;
  onNavigate: (page: AppPage) => void;
  onCreateProfile: () => void;
  profileCount?: number;
}

interface NavItem {
  page: AppPage;
  Icon: React.ComponentType<{ className?: string }>;
  labelKey: string;
}

const NAV_ITEMS: NavItem[] = [
  { page: "profiles", Icon: LuUser, labelKey: "rail.profiles" },
  { page: "proxies", Icon: FiWifi, labelKey: "rail.network" },
  { page: "integrations", Icon: LuPlug, labelKey: "rail.integrations" },
];

const MORE_ITEMS: NavItem[] = [
  {
    page: "import",
    Icon: FaDownload,
    labelKey: "rail.more.importProfile",
  },
  {
    page: "shortcuts",
    Icon: LuKeyboard,
    labelKey: "rail.more.keyboardShortcuts",
  },
];

export function RailNav({
  currentPage,
  onNavigate,
  onCreateProfile,
  profileCount = 0,
}: RailNavProps) {
  const { t } = useTranslation();

  return (
    <aside className="flex flex-col w-64 h-full bg-sidebar border-r border-sidebar-border shrink-0">
      {/* Logo & Branding */}
      <div className="flex items-center gap-3 px-4 h-16 border-b border-sidebar-border">
        <div className="grid place-items-center size-8 rounded-lg bg-primary text-primary-foreground shrink-0">
          <Logo className="size-5" />
        </div>
        <div className="flex flex-col min-w-0">
          <span className="text-sm font-semibold text-sidebar-foreground truncate">
            Dudu Browser
          </span>
          <span className="text-xs text-muted-foreground">
            {t("sidebar.profileCount", { count: profileCount })}
          </span>
        </div>
      </div>

      {/* Navigation */}
      <nav className="flex-1 overflow-y-auto py-4">
        <div className="px-3 space-y-1">
          {NAV_ITEMS.map(({ page, Icon, labelKey }) => {
            const active = currentPage === page;
            return (
              <button
                key={page}
                type="button"
                onClick={() => {
                  onNavigate(page);
                }}
                className={cn(
                  "flex items-center gap-3 w-full px-3 py-2.5 rounded-lg text-sm font-medium transition-colors duration-100 text-left relative",
                  active
                    ? "text-primary bg-primary/10"
                    : "text-muted-foreground hover:text-sidebar-foreground hover:bg-accent/50",
                )}
              >
                {active && (
                  <span
                    aria-hidden="true"
                    className="absolute left-0 top-1 bottom-1 w-[3px] rounded-full bg-primary"
                  />
                )}
                <Icon className="size-5 shrink-0" />
                <span className="truncate">{t(labelKey)}</span>
              </button>
            );
          })}
        </div>

        {/* More section */}
        <div className="mt-4 px-3">
          <div className="h-px bg-sidebar-border mx-3 mb-4" />
          {MORE_ITEMS.map(({ page, Icon, labelKey }) => {
            const active = currentPage === page;
            return (
              <button
                key={page}
                type="button"
                onClick={() => {
                  onNavigate(page);
                }}
                className={cn(
                  "flex items-center gap-3 w-full px-3 py-2.5 rounded-lg text-sm font-medium transition-colors duration-100 text-left relative",
                  active
                    ? "text-primary bg-primary/10"
                    : "text-muted-foreground hover:text-sidebar-foreground hover:bg-accent/50",
                )}
              >
                {active && (
                  <span
                    aria-hidden="true"
                    className="absolute left-0 top-1 bottom-1 w-[3px] rounded-full bg-primary"
                  />
                )}
                <Icon className="size-5 shrink-0" />
                <span className="truncate">{t(labelKey)}</span>
              </button>
            );
          })}
        </div>
      </nav>

      {/* Create Profile Button */}
      <div className="px-3 py-4 border-t border-sidebar-border">
        <button
          type="button"
          onClick={onCreateProfile}
          className="flex items-center justify-center gap-2 w-full px-4 py-2.5 rounded-lg text-sm font-medium bg-accent text-accent-foreground hover:opacity-90 transition-opacity"
        >
          <LuUser className="size-4" />
          {t("sidebar.createProfile")}
        </button>
      </div>

      {/* Settings & Account Footer */}
      <div className="px-3 py-4 border-t border-sidebar-border">
        <button
          type="button"
          onClick={() => {
            onNavigate("settings");
          }}
          className={cn(
            "flex items-center gap-3 w-full px-3 py-2.5 rounded-lg text-sm font-medium transition-colors duration-100 text-left relative",
            currentPage === "settings"
              ? "text-primary bg-primary/10"
              : "text-muted-foreground hover:text-sidebar-foreground hover:bg-accent/50",
          )}
        >
          {currentPage === "settings" && (
            <span
              aria-hidden="true"
              className="absolute left-0 top-1 bottom-1 w-[3px] rounded-full bg-primary"
            />
          )}
          <LuSettings className="size-5 shrink-0" />
          <span className="truncate">{t("rail.settings")}</span>
        </button>
      </div>
    </aside>
  );
}
