import type { RuntimeKind } from "./types";

export const RUNTIMES: Array<{ id: RuntimeKind; short: string; label: string }> = [
  { id: "windowsCli", short: "W", label: "Windows" },
  { id: "wslCli", short: "L", label: "WSL" },
  { id: "desktopApp", short: "D", label: "Desktop" },
];
