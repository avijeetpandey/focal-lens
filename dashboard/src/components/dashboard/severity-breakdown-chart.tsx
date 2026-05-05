"use client";

import { PieChart, Pie, Cell, Tooltip, ResponsiveContainer, Legend } from "recharts";
import { Card, CardContent, CardHeader, CardTitle, CardDescription } from "@/components/ui/card";
import { Skeleton } from "@/components/ui/skeleton";
import type { BatchMeta } from "@/lib/types";

interface Props {
  batches: BatchMeta[];
  loading?: boolean;
}

const REASON_COLORS: Record<string, string> = {
  manual:    "#38bdf8", // sky-400
  threshold: "#f59e0b", // amber-500
  crash:     "#ef4444", // red-500
  periodic:  "#22c55e", // green-500
  sdk_stop:  "#94a3b8", // slate-400
  other:     "#64748b", // slate-500
};

export function SeverityBreakdownChart({ batches, loading }: Props) {
  const counts: Record<string, number> = {};
  for (const b of batches) {
    const key = b.flush_reason || "manual";
    counts[key] = (counts[key] ?? 0) + 1;
  }

  const data = Object.entries(counts).map(([name, value]) => ({
    name,
    value,
    color: REASON_COLORS[name] ?? "#64748b",
  }));

  const isEmpty = data.length === 0;

  return (
    <Card>
      <CardHeader>
        <CardTitle>Flush Reasons</CardTitle>
        <CardDescription>Distribution of flush trigger types.</CardDescription>
      </CardHeader>
      <CardContent>
        <div className="h-52">
          {loading ? (
            <div className="flex h-full flex-col items-center justify-center gap-3">
              <Skeleton className="h-32 w-32 rounded-full" />
              <Skeleton className="h-3 w-24" />
            </div>
          ) : isEmpty ? (
            <div className="flex h-full items-center justify-center">
              <p className="max-w-[14rem] text-center text-xs text-muted-foreground">
                No flush data yet — connect a device to populate this chart.
              </p>
            </div>
          ) : (
            <ResponsiveContainer width="100%" height="100%">
              <PieChart>
                <Pie
                  data={data}
                  cx="50%"
                  cy="45%"
                  innerRadius="55%"
                  outerRadius="75%"
                  paddingAngle={2}
                  dataKey="value"
                  strokeWidth={0}
                >
                  {data.map((slice) => (
                    <Cell key={slice.name} fill={slice.color} />
                  ))}
                </Pie>
                <Tooltip
                  contentStyle={{
                    backgroundColor: "hsl(var(--card))",
                    border: "1px solid hsl(var(--border))",
                    borderRadius: "6px",
                    fontSize: 12,
                  }}
                  itemStyle={{ color: "hsl(var(--foreground))" }}
                  formatter={(value: number) => [`${value} flush${value !== 1 ? "es" : ""}`, ""]}
                />
                <Legend
                  iconType="circle"
                  iconSize={7}
                  formatter={(value) => (
                    <span style={{ fontSize: 11, color: "hsl(var(--muted-foreground))" }}>
                      {value}
                    </span>
                  )}
                />
              </PieChart>
            </ResponsiveContainer>
          )}
        </div>
      </CardContent>
    </Card>
  );
}
