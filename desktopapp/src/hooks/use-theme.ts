import { useEffect, useState } from "react";

export type Theme = "light" | "dark" | "system";

function apply(theme: Theme) {
  const dark = theme === "dark" || (theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.classList.toggle("dark", dark);
  return dark;
}

/** Light/dark/system theme, remembered per machine. */
export function useTheme() {
  const [theme, setTheme] = useState<Theme>(() => {
    try {
      return (localStorage.getItem("carpathum.theme") as Theme) || "dark";
    } catch {
      return "dark";
    }
  });
  const [isDark, setIsDark] = useState(() => apply(theme));

  useEffect(() => {
    setIsDark(apply(theme));
    try {
      localStorage.setItem("carpathum.theme", theme);
    } catch {
      /* ignore */
    }
    if (theme !== "system") return;
    const mq = matchMedia("(prefers-color-scheme: dark)");
    const on = () => setIsDark(apply("system"));
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  }, [theme]);

  return { theme, setTheme, isDark };
}
