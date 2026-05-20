"use client";

import { useTranslation } from "react-i18next";
import { LuLock, LuShieldCheck, LuSparkles } from "react-icons/lu";
import { Logo } from "./icons/logo";
import { RippleButton } from "./ui/ripple";

interface OnboardingPageProps {
  onGetStarted: () => void;
}

export function OnboardingPage({ onGetStarted }: OnboardingPageProps) {
  const { t } = useTranslation();

  return (
    <section className="flex-1 overflow-y-auto bg-background flex items-center justify-center p-8">
      <div className="max-w-2xl w-full flex flex-col items-center text-center">
        {/* Logo + Brand */}
        <div className="grid place-items-center size-20 rounded-2xl bg-primary text-primary-foreground mb-6 shadow-lg shadow-primary/20">
          <Logo className="size-10" />
        </div>

        <h1 className="text-5xl font-bold tracking-tight text-foreground mb-4">
          {t("onboarding.title")}
        </h1>
        <p className="text-lg text-muted-foreground mb-10 max-w-lg leading-relaxed">
          {t("onboarding.subtitle")}
        </p>

        {/* CTA */}
        <RippleButton
          variant="default"
          size="lg"
          onClick={onGetStarted}
          className="bg-accent text-accent-foreground font-semibold text-base px-10 py-6 h-auto rounded-xl hover:brightness-95 mb-16"
        >
          <LuSparkles className="w-5 h-5" />
          {t("onboarding.getStarted")}
        </RippleButton>

        {/* Trust indicators */}
        <div className="grid grid-cols-1 md:grid-cols-3 gap-6 w-full max-w-xl">
          <div className="flex flex-col items-center gap-2 p-4">
            <LuShieldCheck className="text-primary w-7 h-7 mb-1" />
            <h4 className="text-sm font-semibold text-foreground">
              {t("onboarding.trust.privacy")}
            </h4>
            <p className="text-xs text-muted-foreground leading-relaxed">
              {t("onboarding.trust.privacyDesc")}
            </p>
          </div>
          <div className="flex flex-col items-center gap-2 p-4">
            <LuLock className="text-primary w-7 h-7 mb-1" />
            <h4 className="text-sm font-semibold text-foreground">
              {t("onboarding.trust.encryption")}
            </h4>
            <p className="text-xs text-muted-foreground leading-relaxed">
              {t("onboarding.trust.encryptionDesc")}
            </p>
          </div>
          <div className="flex flex-col items-center gap-2 p-4">
            <LuSparkles className="text-primary w-7 h-7 mb-1" />
            <h4 className="text-sm font-semibold text-foreground">
              {t("onboarding.trust.opensource")}
            </h4>
            <p className="text-xs text-muted-foreground leading-relaxed">
              {t("onboarding.trust.opensourceDesc")}
            </p>
          </div>
        </div>
      </div>
    </section>
  );
}
