// ChickenWing - day / night theme (remembered, defaults to the system setting).
// SPDX-License-Identifier: GPL-3.0-or-later
import { setTheme } from "@tauri-apps/api/app";
import { isTauri } from "@tauri-apps/api/core";
import type { ITheme } from "@xterm/xterm";

export type Mode = "dark" | "light";

const saved = typeof localStorage !== "undefined" ? (localStorage.getItem("cw-theme") as Mode | null) : null;
const system: Mode = typeof matchMedia !== "undefined" && matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";

export const theme = $state<{ mode: Mode }>({ mode: saved ?? system });

export function applyTheme() {
  document.documentElement.dataset.theme = theme.mode;
  if (isTauri()) setTheme(theme.mode).catch((e) => console.warn("Could not set native theme", e));
}
export function toggleTheme() {
  theme.mode = theme.mode === "dark" ? "light" : "dark";
  localStorage.setItem("cw-theme", theme.mode);
  applyTheme();
}

export const termThemes: Record<Mode, ITheme> = {
  dark: {
    background: "#14161c", foreground: "#d8dee9", cursor: "#f2994a", cursorAccent: "#14161c", selectionBackground: "#f2994a55",
    black: "#1c1f26", red: "#eb5757", green: "#6fcf97", yellow: "#f2c94c",
    blue: "#56ccf2", magenta: "#bb6bd9", cyan: "#2dd4bf", white: "#d8dee9",
    brightBlack: "#4c566a", brightRed: "#ff7b7b", brightGreen: "#8ee6b0", brightYellow: "#ffe08a",
    brightBlue: "#86dcff", brightMagenta: "#d49bf0", brightCyan: "#5eead4", brightWhite: "#ffffff",
  },
  light: {
    background: "#fbfaf7", foreground: "#2b303b", cursor: "#d9711f", cursorAccent: "#fbfaf7", selectionBackground: "#e07b2840",
    black: "#2b303b", red: "#c0392b", green: "#2f855a", yellow: "#a86a12",
    blue: "#2563eb", magenta: "#8e44ad", cyan: "#0f7f82", white: "#6b7280",
    brightBlack: "#7b8494", brightRed: "#e05252", brightGreen: "#38a169", brightYellow: "#c5851a",
    brightBlue: "#3b82f6", brightMagenta: "#a25bc8", brightCyan: "#14999c", brightWhite: "#4b5563",
  },
};
