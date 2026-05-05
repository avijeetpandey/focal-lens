import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";

// Merges Tailwind class names, resolving conflicts via tailwind-merge so that
// conditional class application works correctly (e.g. `bg-red-500` overrides
// `bg-blue-500` rather than both being emitted).
export function cn(...inputs: ClassValue[]): string {
  return twMerge(clsx(inputs));
}
