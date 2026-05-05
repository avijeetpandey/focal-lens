import type { Metadata } from "next";
import { WorkflowsContent } from "@/components/workflows/workflows-content";

export const metadata: Metadata = { title: "Workflows" };

export default function WorkflowsPage() {
  return <WorkflowsContent />;
}
