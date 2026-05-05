import type { Metadata } from "next";
import { NetworkContent } from "@/components/network/network-content";

export const metadata: Metadata = { title: "Network" };

export default function NetworkPage() {
  return <NetworkContent />;
}
