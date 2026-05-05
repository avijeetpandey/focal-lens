import type { Metadata } from "next";
import { OverviewContent } from "@/components/dashboard/overview-content";

export const metadata: Metadata = { title: "Overview" };

export default function OverviewPage() {
  return <OverviewContent />;
}
