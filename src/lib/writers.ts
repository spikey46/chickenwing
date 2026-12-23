// ChickenWing - pane id -> "send keystrokes to this session", used for broadcast typing.
// SPDX-License-Identifier: GPL-3.0-or-later
export const writers = new Map<string, (data: string) => void>();
