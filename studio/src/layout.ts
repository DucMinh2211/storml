import type { StudioEdge, StudioNode } from './types'

/**
 * Clean layered BFS auto-layout for StorML dialogue graphs (handles cycles & disconnected push nodes).
 */
export function computeAutoLayout(
  nodes: StudioNode[],
  edges: StudioEdge[],
): Record<string, { x: number; y: number }> {
  const byId = new Map(nodes.map((n) => [n.full_name, n]))
  const adj = new Map<string, string[]>()
  const indeg = new Map<string, number>()

  for (const n of nodes) {
    adj.set(n.full_name, [])
    indeg.set(n.full_name, 0)
  }
  for (const e of edges) {
    if (byId.has(e.source) && byId.has(e.target) && e.source !== e.target) {
      adj.get(e.source)!.push(e.target)
      indeg.set(e.target, (indeg.get(e.target) ?? 0) + 1)
    }
  }

  const roots = nodes
    .filter((n) => n.is_entry || (indeg.get(n.full_name) ?? 0) === 0)
    .map((n) => n.full_name)

  const depth = new Map<string, number>()
  const queue: string[] = []
  for (const r of roots) {
    if (!depth.has(r)) {
      depth.set(r, 0)
      queue.push(r)
    }
  }
  for (const n of nodes) {
    if (!depth.has(n.full_name)) {
      depth.set(n.full_name, 0)
      queue.push(n.full_name)
    }
  }

  while (queue.length > 0) {
    const cur = queue.shift()!
    const d = depth.get(cur) ?? 0
    for (const next of adj.get(cur) ?? []) {
      if (!depth.has(next)) {
        depth.set(next, d + 1)
        queue.push(next)
      }
    }
  }

  const layers = new Map<number, string[]>()
  for (const n of nodes) {
    const d = depth.get(n.full_name) ?? 0
    const list = layers.get(d) ?? []
    list.push(n.full_name)
    layers.set(d, list)
  }

  const colW = 340
  const rowH = 190
  const positions: Record<string, { x: number; y: number }> = {}
  for (const [col, ids] of Array.from(layers.entries()).sort((a, b) => a[0] - b[0])) {
    ids.forEach((id, row) => {
      positions[id] = { x: col * colW + 40, y: row * rowH + 40 }
    })
  }
  return positions
}
