import { cn } from "@/lib/utils";
import { TrendingDown, TrendingUp, Minus } from "lucide-react";

interface StatCardProps {
  label: string;
  value: string | number;
  unit?: string;
  trend?: "up" | "down" | "neutral";
  trendLabel?: string;
}

const trendConfig = {
  up: { icon: TrendingUp, color: "text-green-400" },
  down: { icon: TrendingDown, color: "text-red-400" },
  neutral: { icon: Minus, color: "text-slate-500" },
} as const;

export function StatCard({
  label,
  value,
  unit,
  trend,
  trendLabel,
}: StatCardProps) {
  const TrendIcon = trend ? trendConfig[trend].icon : null;
  const trendColor = trend ? trendConfig[trend].color : "";

  return (
    <div className="rounded-lg border border-slate-800 bg-slate-900 p-4">
      <p className="text-xs font-medium uppercase tracking-wider text-slate-500">
        {label}
      </p>
      <div className="mt-2 flex items-end gap-1">
        <span className="text-2xl font-bold tabular-nums text-slate-100">
          {value}
        </span>
        {unit && (
          <span className="mb-0.5 text-sm text-slate-500">{unit}</span>
        )}
      </div>
      {trend && TrendIcon && (
        <div className={cn("mt-1 flex items-center gap-1 text-xs", trendColor)}>
          <TrendIcon className="h-3 w-3" aria-hidden="true" />
          {trendLabel && <span>{trendLabel}</span>}
        </div>
      )}
    </div>
  );
}
