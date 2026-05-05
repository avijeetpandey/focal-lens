"use client";

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState, type ReactNode } from "react";

interface ProvidersProps {
  children: ReactNode;
}

// Wraps the application in all client-side context providers.
// New providers (auth, toast, theme) are added here so layout.tsx stays clean.
export function Providers({ children }: ProvidersProps) {
  // QueryClient is created inside useState so each request gets its own instance
  // in SSR environments, preventing cross-request data leakage.
  const [queryClient] = useState(
    () =>
      new QueryClient({
        defaultOptions: {
          queries: {
            // Data older than 30 seconds is considered stale and will be
            // refetched in the background on the next mount.
            staleTime: 30_000,
            // Retry failed queries up to 2 times with exponential back-off.
            retry: 2,
          },
        },
      })
  );

  return (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
}
