// ChickenWing - `{@attach focusNow}`: takes the keyboard even from a terminal. The autofocus
// attribute does not: what is typed into a dialog would still go to the session under it.
// SPDX-License-Identifier: GPL-3.0-or-later
export const focusNow = (el: HTMLElement) => { el.focus(); };
