import type { StepResult, StudioProject } from './types'

const isTauri =
  typeof window !== 'undefined' &&
  (window.location.protocol === 'tauri:' || window.location.hostname === 'tauri.localhost')
const BASE = (import.meta.env.VITE_API_URL as string | undefined) ?? (isTauri ? 'http://127.0.0.1:7878' : '')

async function call<T>(path: string, body?: unknown): Promise<T> {
  const res = await fetch(`${BASE}${path}`, {
    method: body === undefined ? 'GET' : 'POST',
    headers: body === undefined ? undefined : { 'Content-Type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  const data = await res.json()
  if (!res.ok) {
    throw new Error((data as { error?: string }).error ?? `HTTP ${res.status}`)
  }
  return data as T
}

export const studioApi = {
  getProject: () => call<StudioProject>('/api/v1/studio/project'),
  saveLayout: (layout: Record<string, { x: number; y: number }>) =>
    call<{ saved: boolean }>('/api/v1/studio/layout', { layout }),
  saveNode: (params: { file: string; full_name?: string; parent?: string | null; source: string; create?: boolean }) =>
    call<StudioProject>('/api/v1/studio/node/save', params),
  connectNodes: (from: string, to: string, callSub = false) =>
    call<StudioProject>('/api/v1/studio/node/connect', { from, to, call: callSub }),
  deleteNode: (full_name: string) =>
    call<StudioProject>('/api/v1/studio/node/delete', { full_name }),
  saveLocale: (lang: string, updates: Record<string, string>) =>
    call<StudioProject>('/api/v1/studio/locale/save', { lang, updates }),
  exportLocale: (lang: string, format: 'csv' | 'po') =>
    call<{ filename: string; content: string }>('/api/v1/studio/locale/export', { lang, format }),
  importLocale: (lang: string, format: 'csv' | 'po', content: string) =>
    call<StudioProject>('/api/v1/studio/locale/import', { lang, format, content }),
  saveManifest: (patch: Record<string, unknown>) =>
    call<StudioProject>('/api/v1/studio/manifest/save', patch),
  buildIr: () => call<{ ok: boolean; path: string; nodes: number }>('/api/v1/studio/build', {}),

  // Playtest VM endpoints
  startSession: (params: { entry?: string; locale?: string | null }) =>
    call<{ session_id: string; step: StepResult }>('/api/v1/session/start', {
      entry: params.entry,
      ...(params.locale ? { locale: params.locale } : {}),
    }),
  choose: (session_id: string, choice_index: number) =>
    call<{ session_id: string; step: StepResult }>('/api/v1/session/choose', { session_id, choice_index }),
  undo: (session_id: string) =>
    call<{ session_id: string; step: StepResult }>('/api/v1/session/undo', { session_id }),
  getState: (session_id: string) =>
    call<{ session_id: string; state: Record<string, unknown>; game: Record<string, unknown> }>(
      '/api/v1/session/state',
      { session_id },
    ),
}
