"use client";

import { useTranslation } from "react-i18next";
import { LuShieldCheck, LuSparkles, LuWifi } from "react-icons/lu";
import { RippleButton } from "./ui/ripple";

interface EmptyStateProps {
  onCreateProfile: () => void;
}

export function EmptyState({ onCreateProfile }: EmptyStateProps) {
  const { t } = useTranslation();

  return (
    <section className="flex-1 overflow-y-auto p-container-padding-desktop flex items-center justify-center">
      <div className="max-w-2xl w-full flex flex-col items-center text-center">
        <div className="relative mb-8 w-full max-w-md aspect-square rounded-3xl overflow-hidden bg-gradient-to-br from-primary/5 via-primary/[0.03] to-transparent border border-border flex items-center justify-center">
          <div className="text-[120px] leading-none select-none">
            <div className="relative w-48 h-48 bg-primary/10 rounded-full flex items-center justify-center">
              <LuShieldCheck className="w-24 h-24 text-primary opacity-60" />
            </div>
          </div>
          <div className="absolute inset-0 bg-gradient-to-t from-background via-transparent to-transparent pointer-events-none" />
        </div>
        <h2 className="text-4xl font-semibold tracking-tight text-foreground mb-3">
          {t("dashboard.empty.title")}
        </h2>
        <p className="text-lg text-muted-foreground mb-8 max-w-md leading-relaxed">
          {t("dashboard.empty.description")}
        </p>
        <RippleButton
          variant="default"
          size="lg"
          onClick={onCreateProfile}
          className="bg-accent text-accent-foreground font-semibold text-base px-8 py-6 h-auto rounded-xl hover:brightness-95"
        >
          <LuSparkles className="w-5 h-5" />
          {t("dashboard.empty.createFirst")}
        </RippleButton>

        <div className="mt-20 grid grid-cols-1 md:grid-cols-3 gap-6 w-full">
          <div className="p-6 rounded-2xl bg-card border border-border/20 text-left transition-all hover:-translate-y-1 hover:shadow-md">
            <LuShieldCheck className="text-primary mb-3 w-7 h-7" />
            <h4 className="text-sm font-semibold text-foreground mb-1">
              {t("dashboard.empty.tipTotalIsolation")}
            </h4>
            <p className="text-xs text-muted-foreground leading-relaxed">
              {t("dashboard.empty.tipTotalIsolationDesc")}
            </p>
          </div>
          <div className="p-6 rounded-2xl bg-card border border-border/20 text-left transition-all hover:-translate-y-1 hover:shadow-md">
            <LuWifi className="text-primary mb-3 w-7 h-7" />
            <h4 className="text-sm font-semibold text-foreground mb-1">
              {t("dashboard.empty.tipProxySupport")}
            </h4>
            <p className="text-xs text-muted-foreground leading-relaxed">
              {t("dashboard.empty.tipProxySupportDesc")}
            </p>
          </div>
          <div className="p-6 rounded-2xl bg-card border border-border/20 text-left transition-all hover:-translate-y-1 hover:shadow-md">
            <LuSparkles className="text-primary mb-3 w-7 h-7" />
            <h4 className="text-sm font-semibold text-foreground mb-1">
              {t("dashboard.empty.tipSmartFingerprints")}
            </h4>
            <p className="text-xs text-muted-foreground leading-relaxed">
              {t("dashboard.empty.tipSmartFingerprintsDesc")}
            </p>
          </div>
        </div>
      </div>
    </section>
  );
}
