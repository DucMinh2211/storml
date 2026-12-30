import { localEngine } from './localEngine'
import type { StepResult, StudioProject } from './types'

const isTauri =
  typeof window !== 'undefined' &&
  (window.location.protocol === 'tauri:' || window.location.hostname === 'tauri.localhost')
const BASE = (import.meta.env.VITE_API_URL as string | undefined) ?? (isTauri ? 'http://127.0.0.1:7878' : '')

let browserMode = false

export function isBrowserLocalMode(): boolean {
  return browserMode
}

async function call<T>(path: string, body?: unknown): Promise<T> {
  const res = await fetch(`${BASE}${path}`, {
    method: body === undefined ? 'GET' : 'POST',
    headers: body === undefined ? undefined : { 'Content-Type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  const text = await res.text()
  let data: unknown
  try {
    data = JSON.parse(text)
  } catch {
    throw new Error(`Non-JSON response from ${path}`)
  }
  if (!res.ok) {
    throw new Error((data as { error?: string }).error ?? `HTTP ${res.status}`)
  }
  return data as T
}

export const studioApi = {
  getProject: async (): Promise<StudioProject> => {
    if (browserMode) return localEngine.getProject()
    try {
      return await call<StudioProject>('/api/v1/studio/project')
    } catch {
      // Automatically switch to standalone Browser/GitHub Pages mode when no local Rust server is running.
      browserMode = true
      return localEngine.getProject()
    }
  },
  openDirectoryPicker: async () => {
    browserMode = true
    return localEngine.openDirectoryPicker()
  },
  openFileList: async (files: FileList) => {
    browserMode = true
    return localEngine.openFileList(files)
  },
  saveLayout: (layout: Record<string, { x: number; y: number }>) =>
    browserMode
      ? localEngine.saveLayout(layout)
      : call<{ saved: boolean }>('/api/v1/studio/layout', { layout }),
  saveNode: (params: { file: string; full_name?: string; parent?: string | null; source: string; create?: boolean }) =>
    browserMode
      ? localEngine.saveNode(params)
      : call<StudioProject>('/api/v1/studio/node/save', params),
  connectNodes: (from: string, to: string, callSub = false) =>
    browserMode
      ? localEngine.connectNodes(from, to, callSub)
      : call<StudioProject>('/api/v1/studio/node/connect', { from, to, call: callSub }),
  deleteNode: (full_name: string) =>
    browserMode
      ? localEngine.deleteNode(full_name)
      : call<StudioProject>('/api/v1/studio/node/delete', { full_name }),
  saveLocale: (lang: string, updates: Record<string, string>) =>
    browserMode
      ? localEngine.saveLocale(lang, updates)
      : call<StudioProject>('/api/v1/studio/locale/save', { lang, updates }),
  exportLocale: (lang: string, format: 'csv' | 'po') =>
    browserMode
      ? localEngine.exportLocale(lang, format)
      : call<{ filename: string; content: string }>('/api/v1/studio/locale/export', { lang, format }),
  importLocale: (lang: string, format: 'csv' | 'po', content: string) =>
    browserMode
      ? localEngine.importLocale(lang, format, content)
      : call<StudioProject>('/api/v1/studio/locale/import', { lang, format, content }),
  saveManifest: (patch: Record<string, unknown>) =>
    browserMode
      ? localEngine.saveManifest(patch)
      : call<StudioProject>('/api/v1/studio/manifest/save', patch),
  buildIr: async () => {
    if (browserMode) {
      const proj = localEngine.getProject()
      return { ok: true, path: 'in-browser', nodes: proj.nodes.length }
    }
    return call<{ ok: boolean; path: string; nodes: number }>('/api/v1/studio/build', {})
  },

  // Playtest VM endpoints
  startSession: async (params: { entry?: string; locale?: string | null }) =>
    browserMode
      ? localEngine.startSession(params)
      : call<{ session_id: string; step: StepResult }>('/api/v1/session/start', {
          entry: params.entry,
          ...(params.locale ? { locale: params.locale } : {}),
        }),
  choose: async (session_id: string, choice_index: number) =>
    browserMode
      ? localEngine.choose(session_id, choice_index)
      : call<{ session_id: string; step: StepResult }>('/api/v1/session/choose', { session_id, choice_index }),
  undo: async (session_id: string) =>
    browserMode
      ? localEngine.undo(session_id)
      : call<{ session_id: string; step: StepResult }>('/api/v1/session/undo', { session_id }),
  getState: async (session_id: string) =>
    browserMode
      ? localEngine.getState(session_id)
      : call<{ session_id: string; state: Record<string, unknown>; game: Record<string, unknown> }>(
          '/api/v1/session/state',
          { session_id },
        ),
}
