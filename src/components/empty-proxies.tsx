"use client";

import { useTranslation } from "react-i18next";
import { GoPlus } from "react-icons/go";
import { LuGlobe } from "react-icons/lu";
import { Button } from "@/components/ui/button";

interface EmptyProxiesProps {
  type: "proxies" | "vpns";
  onCreate: () => void;
  onImport?: () => void;
}

export function EmptyProxies({ type, onCreate, onImport }: EmptyProxiesProps) {
  const { t } = useTranslation();

  if (type === "vpns") {
    return (
      <div className="flex flex-col items-center justify-center py-16 px-6 text-center">
        <div className="p-4 bg-primary/10 rounded-2xl mb-5">
          <LuGlobe className="size-8 text-primary" />
        </div>
        <h3 className="text-xl font-semibold text-foreground mb-2">
          {t("vpns.management.noneCreated")}
        </h3>
        <div className="flex gap-3 mt-6">
          {onImport && (
            <Button variant="outline" size="sm" onClick={onImport}>
              {t("common.buttons.import")}
            </Button>
          )}
          <Button size="sm" onClick={onCreate} className="gap-1.5">
            <GoPlus className="size-4" />
            {t("proxies.management.newVpn")}
          </Button>
        </div>
      </div>
    );
  }

  return (
    <div className="flex flex-col items-center justify-center py-16 px-6 text-center">
      <div className="p-4 bg-primary/10 rounded-2xl mb-5">
        <LuGlobe className="size-8 text-primary" />
      </div>
      <h3 className="text-xl font-semibold text-foreground mb-1">
        {t("proxies.management.noneCreated")}
      </h3>
      <p className="text-sm text-muted-foreground max-w-sm">
        {t("proxies.noProxiesDescription")}
      </p>
      <div className="flex gap-3 mt-6">
        {onImport && (
          <Button variant="outline" size="sm" onClick={onImport}>
            {t("common.buttons.import")}
          </Button>
        )}
        <Button size="sm" onClick={onCreate} className="gap-1.5">
          <GoPlus className="size-4" />
          {t("proxies.management.newProxy")}
        </Button>
      </div>
    </div>
  );
}
