import type { Metadata } from "next";
import { EventLogContent } from "@/components/events/event-log-content";

export const metadata: Metadata = { title: "Event Log" };

export default function EventsPage() {
  return <EventLogContent />;
}
