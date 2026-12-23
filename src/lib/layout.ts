// ChickenWing - split layout of a tab: a binary tree of panes.
// Terminals are rendered flat (keyed by pane id) and only positioned from this
// tree, so splitting or closing never restarts a running session.
// SPDX-License-Identifier: GPL-3.0-or-later

export type Dir = "row" | "col"; // row = side by side (split right), col = stacked (split down)
export type Node =
  | { kind: "leaf"; id: string; pane: string }
  | { kind: "split"; id: string; dir: Dir; ratio: number; a: Node; b: Node };

export type Rect = { x: number; y: number; w: number; h: number }; // fractions 0..1
export type Divider = { node: string; dir: Dir; rect: Rect; area: Rect };

const nid = () => crypto.randomUUID();
export const leaf = (pane: string): Node => ({ kind: "leaf", id: nid(), pane });

/** Panes laid out evenly: `n` panes in a grid of rows. */
export function grid(panes: string[]): Node {
  const n = panes.length;
  const cols = n <= 3 ? n : Math.ceil(Math.sqrt(n));
  const rows: string[][] = [];
  for (let i = 0; i < n; i += cols) rows.push(panes.slice(i, i + cols));
  const chain = (items: Node[], dir: Dir): Node =>
    items.length === 1
      ? items[0]
      : { kind: "split", id: nid(), dir, ratio: 1 / items.length, a: items[0], b: chain(items.slice(1), dir) };
  return chain(rows.map((r) => chain(r.map(leaf), "row")), "col");
}

/** Split the leaf holding `target`: the new pane goes right (row) or below (col). */
export function split(root: Node, target: string, pane: string, dir: Dir): Node {
  if (root.kind === "leaf")
    return root.pane === target ? { kind: "split", id: nid(), dir, ratio: 0.5, a: root, b: leaf(pane) } : root;
  return { ...root, a: split(root.a, target, pane, dir), b: split(root.b, target, pane, dir) };
}

/** Put a whole layout `sub` (another tab's panes) next to the leaf holding `target`. */
export function graft(root: Node, target: string, sub: Node, dir: Dir): Node {
  if (root.kind === "leaf")
    return root.pane === target ? { kind: "split", id: nid(), dir, ratio: 0.5, a: root, b: sub } : root;
  return { ...root, a: graft(root.a, target, sub, dir), b: graft(root.b, target, sub, dir) };
}

/** Remove a pane; its sibling takes the parent's place. Null when nothing is left. */
export function remove(root: Node, pane: string): Node | null {
  if (root.kind === "leaf") return root.pane === pane ? null : root;
  const a = remove(root.a, pane), b = remove(root.b, pane);
  if (!a) return b;
  if (!b) return a;
  return { ...root, a, b };
}

export function setRatio(root: Node, id: string, ratio: number): Node {
  if (root.kind === "leaf") return root;
  if (root.id === id) return { ...root, ratio: Math.min(0.9, Math.max(0.1, ratio)) };
  return { ...root, a: setRatio(root.a, id, ratio), b: setRatio(root.b, id, ratio) };
}

/** Rectangles of every pane and every divider. */
export function measure(root: Node, area: Rect = { x: 0, y: 0, w: 1, h: 1 }) {
  const panes = new Map<string, Rect>();
  const dividers: Divider[] = [];
  const walk = (n: Node, r: Rect) => {
    if (n.kind === "leaf") { panes.set(n.pane, r); return; }
    if (n.dir === "row") {
      const wa = r.w * n.ratio;
      walk(n.a, { x: r.x, y: r.y, w: wa, h: r.h });
      walk(n.b, { x: r.x + wa, y: r.y, w: r.w - wa, h: r.h });
      dividers.push({ node: n.id, dir: "row", rect: { x: r.x + wa, y: r.y, w: 0, h: r.h }, area: r });
    } else {
      const ha = r.h * n.ratio;
      walk(n.a, { x: r.x, y: r.y, w: r.w, h: ha });
      walk(n.b, { x: r.x, y: r.y + ha, w: r.w, h: r.h - ha });
      dividers.push({ node: n.id, dir: "col", rect: { x: r.x, y: r.y + ha, w: r.w, h: 0 }, area: r });
    }
  };
  walk(root, area);
  return { panes, dividers };
}
