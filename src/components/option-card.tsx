"use client";

import type { ReactNode } from "react";

import { Badge } from "@/components/ui/badge";
import { cn } from "@/lib/utils";

interface OptionCardProps {
  selected?: boolean;
  onClick?: () => void;
  icon?: ReactNode;
  title: string;
  description?: string;
  badge?: string;
  disabled?: boolean;
}

export function OptionCard({
  selected = false,
  onClick,
  icon,
  title,
  description,
  badge,
  disabled = false,
}: OptionCardProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      className={cn(
        "flex items-start gap-4 p-4 w-full text-left rounded-lg border-2 bg-card shadow-sm transition-all",
        selected
          ? "border-primary ring-2 ring-primary/20"
          : "border-border hover:border-primary/40",
        disabled && "opacity-50 cursor-not-allowed",
      )}
    >
      {icon && (
        <div className="flex shrink-0 items-center justify-center size-10 rounded-lg bg-muted">
          {icon}
        </div>
      )}
      <div className="flex flex-col gap-1 flex-1 min-w-0">
        <div className="flex items-center gap-2">
          <span className="text-sm font-semibold text-foreground">{title}</span>
          {badge && (
            <Badge variant="secondary" className="text-[10px] px-1.5 py-0">
              {badge}
            </Badge>
          )}
        </div>
        {description && (
          <span className="text-xs text-muted-foreground">{description}</span>
        )}
      </div>
    </button>
  );
}
