export type VisualStmt =
  | { kind: 'line'; speaker: string | null; text: string; mood: string }
  | {
      kind: 'choice'
      sticky: boolean
      text: string
      cond: string
      require: string
      reason: string
      fallback: boolean
      target: string
      call: boolean
      body: VisualStmt[]
    }
  | { kind: 'divert'; target: string; call: boolean }
  | { kind: 'set'; path: string; op: '=' | '+=' | '-='; value: string }
  | { kind: 'emit'; name: string; args: string }
  | { kind: 'if'; branches: Array<{ cond: string; body: VisualStmt[] }>; otherwise: VisualStmt[] | null }
  | {
      kind: 'roll'
      skill: string
      dc: string
      advantage: string
      disadvantage: string
      bonus: string
      branches: Array<{ outcome: string; body: VisualStmt[] }>
    }
  | { kind: 'passive'; skill: string; dc: string; bonus: string; success: VisualStmt[]; failure: VisualStmt[] }
  | { kind: 'raw'; source: string }

export interface StudioNode {
  full_name: string
  name: string
  parent: string | null
  file: string
  is_entry: boolean
  is_hub: boolean
  is_push: boolean
  has_issue: boolean
  decorators: string[]
  preview: string[]
  stmts: VisualStmt[]
  source: string
}

export interface StudioEdge {
  id: string
  source: string
  target: string
  label: string
  call: boolean
}

export interface StudioDiagnostic {
  code: string
  severity: 'error' | 'warning' | 'info'
  file: string
  line: number
  col: number
  node: string | null
  message: string
  help: string | null
}

export interface LocaleRow {
  key: string
  context: string
  source: string
}

export interface CharacterInfo {
  name: string
  role: string | null
  portrait: string | null
}

export interface SkillInfo {
  label: string
  stat: string | null
}

export interface StudioProject {
  name: string
  root: string
  entry: string | null
  locale: string | null
  files: string[]
  manifest: {
    strict: boolean
    characters: Record<string, CharacterInfo>
    skills: Record<string, SkillInfo>
    state: Record<string, unknown>
    game: Record<string, unknown>
    events: Record<string, Record<string, string>>
    rules: {
      dice_count: number
      dice_sides: number
      crit_success: number
      crit_failure: number
      lock_display: string
    }
  }
  nodes: StudioNode[]
  edges: StudioEdge[]
  diagnostics: StudioDiagnostic[]
  layout: Record<string, { x: number; y: number }>
  locales: {
    langs: string[]
    entries: Record<string, Record<string, string>>
    rows: LocaleRow[]
  }
}

export interface StepResult {
  status: 'awaiting_choice' | 'awaiting_roll' | 'ended'
  node: string
  lines: Array<{
    speaker_id: string | null
    speaker_name: string | null
    speaker_role: string | null
    text: string
    attrs: Record<string, string>
    duration_ms: number
  }>
  rolls: Array<{
    passive: boolean
    skill: string
    skill_label: string
    dc: number
    rolls: number[]
    chosen_die: number
    bonus: number
    total: number
    advantage: number
    outcome: string
  }>
  events: Array<{ name: string; args: Record<string, unknown> }>
  state_diff: Record<string, unknown>
  choices: Array<{
    index: number
    text: string
    enabled: boolean
    lock_reason: string | null
    once: boolean
    is_fallback: boolean
  }>
}
