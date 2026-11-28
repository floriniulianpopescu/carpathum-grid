import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Loader2 } from "lucide-react";

import { AppShell } from "@/components/app-shell";
import { LoginScreen } from "@/components/login-screen";
import { Toaster } from "@/components/ui/sonner";
import { TooltipProvider } from "@/components/ui/tooltip";
import { AppProvider, useApp } from "@/hooks/use-app";
import { useTheme } from "@/hooks/use-theme";
import { ApiError } from "@/lib/api";

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: 15_000,
      refetchOnWindowFocus: false,
      retry: (n, e) => !(e instanceof ApiError && e.status >= 400 && e.status < 500) && n < 2,
    },
  },
});

function Root() {
  const { auth } = useApp();
  const { theme, setTheme, isDark } = useTheme();
  if (auth.kind === "loading")
    return (
      <div className="flex h-full items-center justify-center text-muted-foreground">
        <Loader2 className="size-5 animate-spin" />
      </div>
    );
  if (auth.kind === "signedOut") return <LoginScreen notice={auth.error} />;
  return <AppShell theme={theme} setTheme={setTheme} isDark={isDark} />;
}

export default function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <TooltipProvider delayDuration={200}>
        <AppProvider>
          <Root />
          <Toaster position="top-right" richColors closeButton />
        </AppProvider>
      </TooltipProvider>
    </QueryClientProvider>
  );
}
