"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import {
  LayoutDashboard,
  Layers,
  Network,
  Workflow,
  Settings,
  Telescope,
  Activity,
} from "lucide-react";
import { cn } from "@/lib/utils";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Separator } from "@/components/ui/separator";

interface NavItem {
  label: string;
  href: string;
  icon: React.ElementType;
}

const NAV_ITEMS: NavItem[] = [
  { label: "Overview",  href: "/",          icon: LayoutDashboard },
  { label: "Event Log", href: "/events",    icon: Layers },
  { label: "Network",   href: "/network",   icon: Network },
  { label: "Workflows", href: "/workflows", icon: Workflow },
];

const SECONDARY_ITEMS: NavItem[] = [
  { label: "Settings",  href: "/settings",  icon: Settings },
];

function NavLink({ item, onClick }: { item: NavItem; onClick?: () => void }) {
  const pathname = usePathname();
  const isActive = item.href === "/" ? pathname === "/" : pathname.startsWith(item.href);
  const Icon = item.icon;

  return (
    <Link
      href={item.href}
      onClick={onClick}
      className={cn(
        "flex items-center gap-2.5 rounded-md px-2.5 py-1.5 text-sm font-medium transition-colors",
        isActive
          ? "bg-accent text-foreground"
          : "text-muted-foreground hover:bg-accent/60 hover:text-foreground"
      )}
      aria-current={isActive ? "page" : undefined}
    >
      <Icon className="h-4 w-4 shrink-0" aria-hidden="true" />
      {item.label}
    </Link>
  );
}

interface SidebarContentProps {
  onNavClick?: () => void;
}

export function SidebarContent({ onNavClick }: SidebarContentProps) {
  return (
    <div className="flex h-full flex-col">
      {/* Logo */}
      <div className="flex h-12 items-center gap-2 border-b border-border px-4">
        <Telescope className="h-4 w-4 text-brand-400" aria-hidden="true" />
        <span className="text-sm font-semibold tracking-tight">Focal Lens</span>
      </div>

      {/* Navigation */}
      <ScrollArea className="flex-1">
        <nav className="space-y-0.5 p-2" aria-label="Primary navigation">
          {NAV_ITEMS.map((item) => (
            <NavLink key={item.href} item={item} onClick={onNavClick} />
          ))}

          <Separator className="my-2" />

          {SECONDARY_ITEMS.map((item) => (
            <NavLink key={item.href} item={item} onClick={onNavClick} />
          ))}
        </nav>
      </ScrollArea>

      {/* Footer */}
      <div className="border-t border-border px-4 py-3">
        <div className="flex items-center gap-1.5">
          <Activity className="h-3 w-3 text-green-400" aria-hidden="true" />
          <p className="text-xs text-muted-foreground">focal-lens v0.1.0</p>
        </div>
      </div>
    </div>
  );
}

export function Sidebar() {
  return (
    <aside className="hidden w-52 shrink-0 border-r border-border bg-card md:flex md:flex-col">
      <SidebarContent />
    </aside>
  );
}
