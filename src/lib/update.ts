// ChickenWing - asks GitHub whether a newer release exists (notify only, nothing is downloaded).
// SPDX-License-Identifier: GPL-3.0-or-later
import { getVersion } from "@tauri-apps/api/app";

const LATEST = "https://api.github.com/repos/spikey46/chickenwing/releases/latest";
/** Always the newest release, also when another one comes out while the app is running. */
const DOWNLOAD = "https://github.com/spikey46/chickenwing/releases/latest";

export interface Update {
  version: string;
  /** Page of the latest release, with the downloads. */
  url: string;
}

/** true when version `a` is newer than `b` ("0.10.0" > "0.9.3"); a leading "v" is ignored. */
export function newer(a: string, b: string): boolean {
  const parts = (v: string) => v.replace(/^v/, "").split(/[.+-]/).map((x) => parseInt(x, 10) || 0);
  const [x, y] = [parts(a), parts(b)];
  for (let i = 0; i < 3; i++) {
    if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) > (y[i] ?? 0);
  }
  return false;
}

/** The latest published release when it is newer than this build, else null. Throws when offline. */
export async function checkUpdate(): Promise<Update | null> {
  const current = await getVersion();
  const res = await fetch(LATEST, { headers: { Accept: "application/vnd.github+json" } });
  if (!res.ok) return null; // 404 = no release yet, 403 = rate limit
  const rel = await res.json();
  if (typeof rel.tag_name !== "string") return null;
  return newer(rel.tag_name, current) ? { version: rel.tag_name.replace(/^v/, ""), url: DOWNLOAD } : null;
}
