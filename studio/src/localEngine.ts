/**
 * Pure client-side StorML engine for GitHub Pages / standalone browser mode.
 * Supports:
 * - PC Chrome/Edge: File System Access API (`showDirectoryPicker`) with direct read/write to local folders.
 * - Android / Safari / Firefox: `<input webkitdirectory>` folder import + file download export.
 * - Zero-setup built-in Mực Nôm demo story so GitHub Pages opens immediately with live Graph, Visual Blocks, Locale & Playtest.
 */
import type { StepResult, StudioEdge, StudioNode, StudioProject, VisualStmt } from './types'

interface VirtualFile {
  rel: string
  text: string
  handle?: FileSystemFileHandle
}

const DEMO_FILES: Record<string, string> = {
  'storml.toml': `[project]
name = "Đền Thiết Tượng (Web Demo)"
entry = "moi_stele"
locale = "vi"

[rules]
dice = "1d20"
crit_success = 20
crit_failure = 1
lock_display = "disabled"

[skills]
persuasion = { label = "Thuyết phục", base_stat = "charisma" }
insight = { label = "Thấu cảm", base_stat = "wisdom" }

[characters.moi]
name = "Hồn cu Mồi"
role = "Người nhóm lò"

[characters.bandit]
name = "Tên cướp"
role = "Áo giáp giặc, mặt bịt khăn"

[state.flags]
met_moi = false
bandit_spared = false
`,
  'stories/demo.storml.md': `# moi_stele
@entry
@hub
moi: Ơ, ai đấy? Người của vua à? Thầy đang bận lắm, nhưng em rảnh! Lửa trong đền là lửa của em đấy nhé.
* [Hỏi cách qua lò đúc ấn] -> .ask_puzzle
* [Xuống hang ngập gặp Tên cướp] -> bandit_encounter
* [Cảm ơn em] @fallback -> END

## ask_puzzle
moi: Lò nguội ngắt thế này, đồng đủ rồi thì chỉ cần một mồi lửa của em thôi!
-> moi_stele

# bandit_encounter
> Dưới lòng kênh khô cạn, một kẻ mặc áo giáp giặc đang quỳ bên nửa lưỡi kiếm gãy.
bandit: Ấn cửa chính điện ở trong người ta đây. Muốn lấy thì bước xuống.
+ [Thuyết phục] -> .persuade
* [Rút bùa nghênh chiến] -> END

## persuade
#roll skill: persuasion, dc: 12
#on success
  bandit: Ngươi tinh mắt đấy. Ta cho ngươi qua lần này.
  #set flags.bandit_spared = true
  -> END
#on failure
  bandit: Đừng nhắc tới thanh kiếm đó trước mặt ta!
  -> END
#end
`,
  'locales/en.toml': `[meta]
locale = "en"
name = "English"

[characters.moi]
name = "Spirit of Little Mồi"
role = "Hearth tender"

[characters.bandit]
name = "The Masked Bandit"
role = "Enemy armor, cloth over his face"

[strings]
"moi_stele.l0" = "Oh, who's there? The king's envoy? Master is busy, but I'm free! All the fire in this temple is mine!"
"moi_stele.c0" = "Ask how to get past the casting forge"
"moi_stele.c1" = "Descend into the cave to face the Bandit"
"moi_stele.c2" = "Thank you, little one"
"moi_stele.ask_puzzle.l0" = "The hearth is cold—once you have bronze, all it needs is a spark of my fire!"
"bandit_encounter.l0" = "Along the drained channel bed, a figure in enemy armor kneels beside half a broken blade."
"bandit_encounter.l1" = "The inner hall's seal is right here on me. Step down if you want it."
"bandit_encounter.c0" = "Persuade him"
"bandit_encounter.c1" = "Draw talisman and fight"
`,
}

class LocalBrowserEngine {
  private dirHandle: FileSystemDirectoryHandle | null = null
  private files = new Map<string, VirtualFile>()
  private layout: Record<string, { x: number; y: number }> = {}
  private sessions = new Map<string, { node: string; locale: string | null; state: Record<string, unknown>; history: string[] }>()
  public modeLabel = 'Web Demo (in-browser)'

  constructor() {
    for (const [rel, text] of Object.entries(DEMO_FILES)) {
      this.files.set(rel, { rel, text })
    }
  }

  public hasDirectWrite(): boolean {
    return this.dirHandle !== null
  }

  public async openDirectoryPicker(): Promise<StudioProject> {
    const picker = (window as unknown as { showDirectoryPicker?: () => Promise<FileSystemDirectoryHandle> })
      .showDirectoryPicker
    if (!picker) {
      throw new Error('Directory picker not supported in this browser; use Folder Upload instead.')
    }
    const dir = await picker()
    this.dirHandle = dir
    this.files.clear()
    await this.scanDir(dir, '')
    this.modeLabel = `Local Folder: ${dir.name} (live save)`
    return this.getProject()
  }

  public async openFileList(list: FileList): Promise<StudioProject> {
    this.dirHandle = null
    this.files.clear()
    let rootName = 'Local Folder'
    for (const file of Array.from(list)) {
      const fullRel = (file.webkitRelativePath || file.name).replace(/\\/g, '/')
      const slash = fullRel.indexOf('/')
      const rel = slash > 0 ? fullRel.slice(slash + 1) : fullRel
      if (slash > 0) rootName = fullRel.slice(0, slash)
      if (
        rel === 'storml.toml' ||
        rel.endsWith('.storml') ||
        rel.endsWith('.storml.md') ||
        (rel.startsWith('locales/') && rel.endsWith('.toml')) ||
        rel === '.storml/layout.json'
      ) {
        const text = await file.text()
        if (rel === '.storml/layout.json') {
          try {
            this.layout = JSON.parse(text)
          } catch {
            // ignore
          }
        } else {
          this.files.set(rel, { rel, text })
        }
      }
    }
    this.modeLabel = `Imported: ${rootName} (download to save)`
    return this.getProject()
  }

  private async scanDir(dir: FileSystemDirectoryHandle, prefix: string) {
    const iter = (dir as unknown as { entries: () => AsyncIterable<[string, FileSystemHandle]> }).entries()
    for await (const [name, handle] of iter) {
      if (name === 'node_modules' || name === '.git' || name === 'target') continue
      const rel = prefix ? `${prefix}/${name}` : name
      if (handle.kind === 'directory') {
        await this.scanDir(handle as FileSystemDirectoryHandle, rel)
      } else if (
        name === 'storml.toml' ||
        name.endsWith('.storml') ||
        name.endsWith('.storml.md') ||
        (rel.startsWith('locales/') && name.endsWith('.toml')) ||
        rel === '.storml/layout.json'
      ) {
        const fh = handle as FileSystemFileHandle
        const f = await fh.getFile()
        const text = await f.text()
        if (rel === '.storml/layout.json') {
          try {
            this.layout = JSON.parse(text)
          } catch {
            // ignore
          }
        } else {
          this.files.set(rel, { rel, text, handle: fh })
        }
      }
    }
  }

  private async writeVirtualFile(rel: string, text: string) {
    const existing = this.files.get(rel)
    this.files.set(rel, { rel, text, handle: existing?.handle })
    if (this.dirHandle) {
      const fh = existing?.handle ?? (await this.ensureHandle(this.dirHandle, rel))
      const writable = await fh.createWritable()
      await writable.write(text)
      await writable.close()
      this.files.set(rel, { rel, text, handle: fh })
    }
  }

  private async ensureHandle(root: FileSystemDirectoryHandle, rel: string): Promise<FileSystemFileHandle> {
    const parts = rel.split('/').filter(Boolean)
    let cur = root
    for (let i = 0; i < parts.length - 1; i++) {
      cur = await cur.getDirectoryHandle(parts[i], { create: true })
    }
    return cur.getFileHandle(parts[parts.length - 1], { create: true })
  }

  public getProject(): StudioProject {
    const manifestText = this.files.get('storml.toml')?.text ?? ''
    const manifest = parseSimpleManifest(manifestText)
    const storyFiles = Array.from(this.files.values())
      .filter((f) => f.rel.endsWith('.storml') || f.rel.endsWith('.storml.md'))
      .sort((a, b) => a.rel.localeCompare(b.rel))

    const nodes: StudioNode[] = []
    const edges: StudioEdge[] = []
    let edgeSeq = 0

    for (const f of storyFiles) {
      const parsed = parseSimpleStoryFile(f.rel, f.text)
      for (const n of parsed) {
        nodes.push(n)
      }
    }
    const nodeIds = new Set(nodes.map((n) => n.full_name))
    for (const n of nodes) {
      for (const e of extractSimpleEdges(n, nodeIds)) {
        edges.push({ ...e, id: `e${edgeSeq++}_${e.source}_${e.target}` })
      }
    }

    const langs: string[] = []
    const entries: Record<string, Record<string, string>> = {}
    for (const f of this.files.values()) {
      if (f.rel.startsWith('locales/') && f.rel.endsWith('.toml')) {
        const lang = f.rel.slice('locales/'.length, -'.toml'.length)
        langs.push(lang)
        entries[lang] = parseSimpleLocaleToml(f.text)
      }
    }
    langs.sort()

    const rows: StudioProject['locales']['rows'] = []
    for (const [id, c] of Object.entries(manifest.characters)) {
      rows.push({ key: `char.${id}.name`, context: `character:${id} name`, source: c.name })
      if (c.role) rows.push({ key: `char.${id}.role`, context: `character:${id} role`, source: c.role })
    }
    for (const n of nodes) {
      let li = 0
      let ci = 0
      for (const s of n.stmts) {
        if (s.kind === 'line' && s.text.trim()) {
          rows.push({ key: `${n.full_name}.l${li++}`, context: `${n.full_name} (${s.speaker ?? 'narration'})`, source: s.text })
        } else if (s.kind === 'choice' && s.text.trim()) {
          rows.push({ key: `${n.full_name}.c${ci++}`, context: `${n.full_name} (choice)`, source: s.text })
        }
      }
    }

    return {
      name: manifest.name || this.modeLabel,
      root: this.modeLabel,
      entry: manifest.entry ?? nodes.find((n) => n.is_entry)?.full_name ?? nodes[0]?.full_name ?? null,
      locale: manifest.locale,
      files: storyFiles.map((f) => f.rel),
      manifest: {
        strict: manifest.strict,
        characters: manifest.characters,
        skills: manifest.skills,
        state: manifest.state,
        game: manifest.game,
        events: manifest.events,
        rules: manifest.rules,
      },
      nodes,
      edges,
      diagnostics: [],
      layout: this.layout,
      locales: { langs, entries, rows },
    }
  }

  public async saveLayout(layout: Record<string, { x: number; y: number }>) {
    this.layout = layout
    if (this.dirHandle) {
      await this.writeVirtualFile('.storml/layout.json', JSON.stringify(layout, null, 2))
    }
    return { saved: true }
  }

  public async saveNode(params: { file: string; full_name?: string; parent?: string | null; source: string; create?: boolean }) {
    const existing = this.files.get(params.file)?.text ?? ''
    let nextText = existing
    if (params.create) {
      nextText = `${existing.trimEnd()}\n\n${params.source.trim()}\n`
    } else if (params.full_name) {
      const nodes = parseSimpleStoryFile(params.file, existing)
      const replaced = nodes.map((n) => (n.full_name === params.full_name ? params.source.trim() : n.source.trim()))
      nextText = `${replaced.join('\n\n')}\n`
    }
    await this.writeVirtualFile(params.file, nextText)
    return this.getProject()
  }

  public async connectNodes(from: string, to: string, callSub = false) {
    const proj = this.getProject()
    const node = proj.nodes.find((n) => n.full_name === from)
    if (!node) throw new Error(`Node ${from} not found`)
    const nextSrc = `${node.source.trimEnd()}\n${callSub ? '=>' : '->'} ${to}\n`
    return this.saveNode({ file: node.file, full_name: from, parent: node.parent, source: nextSrc })
  }

  public async deleteNode(fullName: string) {
    const proj = this.getProject()
    const node = proj.nodes.find((n) => n.full_name === fullName)
    if (!node) throw new Error(`Node ${fullName} not found`)
    const existing = this.files.get(node.file)?.text ?? ''
    const kept = parseSimpleStoryFile(node.file, existing)
      .filter((n) => n.full_name !== fullName)
      .map((n) => n.source.trim())
    await this.writeVirtualFile(node.file, `${kept.join('\n\n')}\n`)
    return this.getProject()
  }

  public async saveLocale(lang: string, updates: Record<string, string>) {
    const rel = `locales/${lang}.toml`
    const cur = parseSimpleLocaleToml(this.files.get(rel)?.text ?? '')
    Object.assign(cur, updates)
    const proj = this.getProject()
    const lines = [`[meta]`, `locale = "${lang}"`, `name = "${lang.toUpperCase()}"`, ``]
    for (const id of Object.keys(proj.manifest.characters)) {
      lines.push(`[characters.${id}]`)
      lines.push(`name = ${JSON.stringify(cur[`char.${id}.name`] ?? '')}`)
      lines.push(`role = ${JSON.stringify(cur[`char.${id}.role`] ?? '')}`)
      lines.push('')
    }
    lines.push('[strings]')
    for (const row of proj.locales.rows) {
      if (row.key.startsWith('char.')) continue
      lines.push(`${JSON.stringify(row.key)} = ${JSON.stringify(cur[row.key] ?? '')}`)
    }
    await this.writeVirtualFile(rel, `${lines.join('\n')}\n`)
    return this.getProject()
  }

  public async exportLocale(lang: string, format: 'csv' | 'po') {
    const proj = this.getProject()
    const map = proj.locales.entries[lang] ?? {}
    if (format === 'po') {
      const out = [`msgid ""\nmsgstr ""\n"Language: ${lang}\\n"\n"Content-Type: text/plain; charset=UTF-8\\n"\n`]
      for (const r of proj.locales.rows) {
        out.push(`#. ${r.context}\nmsgctxt ${JSON.stringify(r.key)}\nmsgid ${JSON.stringify(r.source)}\nmsgstr ${JSON.stringify(map[r.key] ?? '')}\n`)
      }
      return { filename: `${lang}.po`, content: out.join('\n') }
    }
    const esc = (s: string) => (/[",\n\r]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s)
    const rows = ['\uFEFFkey,context,source,translation']
    for (const r of proj.locales.rows) {
      rows.push([r.key, r.context, r.source, map[r.key] ?? ''].map(esc).join(','))
    }
    return { filename: `${lang}.csv`, content: `${rows.join('\r\n')}\r\n` }
  }

  public async importLocale(lang: string, format: 'csv' | 'po', content: string) {
    const updates: Record<string, string> = {}
    if (format === 'po') {
      let ctx = ''
      for (const raw of content.split(/\r?\n/)) {
        const line = raw.trim()
        if (line.startsWith('msgctxt ')) ctx = JSON.parse(line.slice(8))
        else if (line.startsWith('msgstr ') && ctx) {
          const val = JSON.parse(line.slice(7))
          if (val) updates[ctx] = val
          ctx = ''
        }
      }
    } else {
      for (const line of content.replace(/^\uFEFF/, '').split(/\r?\n/).slice(1)) {
        const cols = line.split(',')
        if (cols.length >= 4 && cols[0].trim() && cols[3].trim()) {
          updates[cols[0].trim()] = cols.slice(3).join(',').replace(/^"|"$/g, '').replace(/""/g, '"')
        }
      }
    }
    return this.saveLocale(lang, updates)
  }

  public async saveManifest(patch: Record<string, unknown>) {
    const p = patch.project as { name?: string; entry?: string; locale?: string; strict?: boolean } | undefined
    const lines = [`[project]`]
    if (p?.name) lines.push(`name = ${JSON.stringify(p.name)}`)
    if (p?.entry) lines.push(`entry = ${JSON.stringify(p.entry)}`)
    if (p?.locale) lines.push(`locale = ${JSON.stringify(p.locale)}`)
    if (p?.strict !== undefined) lines.push(`strict = ${p.strict}`)
    lines.push('')
    const chars = (patch.characters ?? {}) as Record<string, { name: string; role?: string | null }>
    for (const [id, c] of Object.entries(chars)) {
      lines.push(`[characters.${id}]`, `name = ${JSON.stringify(c.name)}`)
      if (c.role) lines.push(`role = ${JSON.stringify(c.role)}`)
      lines.push('')
    }
    const skills = (patch.skills ?? {}) as Record<string, { label: string; stat?: string | null }>
    if (Object.keys(skills).length > 0) {
      lines.push('[skills]')
      for (const [id, s] of Object.entries(skills)) {
        lines.push(`${id} = { label = ${JSON.stringify(s.label)}${s.stat ? `, base_stat = ${JSON.stringify(s.stat)}` : ''} }`)
      }
      lines.push('')
    }
    await this.writeVirtualFile('storml.toml', `${lines.join('\n')}\n`)
    return this.getProject()
  }

  public startSession(params: { entry?: string; locale?: string | null }): { session_id: string; step: StepResult } {
    const proj = this.getProject()
    const nodeId = params.entry ?? proj.entry ?? proj.nodes[0]?.full_name ?? ''
    const sid = `web_${Date.now()}`
    this.sessions.set(sid, { node: nodeId, locale: params.locale ?? null, state: { ...proj.manifest.state }, history: [] })
    return { session_id: sid, step: this.renderStep(proj, nodeId, params.locale ?? null) }
  }

  public choose(sid: string, idx: number): { session_id: string; step: StepResult } {
    const sess = this.sessions.get(sid)
    if (!sess) throw new Error('Session not found')
    const proj = this.getProject()
    const cur = proj.nodes.find((n) => n.full_name === sess.node)
    const choices = (cur?.stmts ?? []).filter((s): s is Extract<VisualStmt, { kind: 'choice' }> => s.kind === 'choice')
    const picked = choices[idx]
    if (!picked || !picked.target || picked.target === 'END') {
      return { session_id: sid, step: { status: 'ended', node: sess.node, lines: [], rolls: [], events: [], state_diff: {}, choices: [] } }
    }
    const target = picked.target.startsWith('.') ? `${cur?.parent ?? cur?.name}${picked.target}` : picked.target
    sess.history.push(sess.node)
    sess.node = target
    return { session_id: sid, step: this.renderStep(proj, target, sess.locale) }
  }

  public undo(sid: string): { session_id: string; step: StepResult } {
    const sess = this.sessions.get(sid)
    if (!sess || sess.history.length === 0) throw new Error('Nothing to undo')
    sess.node = sess.history.pop()!
    return { session_id: sid, step: this.renderStep(this.getProject(), sess.node, sess.locale) }
  }

  public getState(sid: string) {
    const sess = this.sessions.get(sid)
    return { session_id: sid, state: sess?.state ?? {}, game: {} }
  }

  private renderStep(proj: StudioProject, nodeId: string, locale: string | null): StepResult {
    const node = proj.nodes.find((n) => n.full_name === nodeId)
    if (!node) return { status: 'ended', node: nodeId, lines: [], rolls: [], events: [], state_diff: {}, choices: [] }
    const locMap = locale ? proj.locales.entries[locale] ?? {} : {}
    const lines: StepResult['lines'] = []
    const choices: StepResult['choices'] = []
    let li = 0
    let ci = 0
    for (const s of node.stmts) {
      if (s.kind === 'line') {
        const key = `${node.full_name}.l${li++}`
        const sp = s.speaker ? proj.manifest.characters[s.speaker] : null
        const spName = s.speaker ? locMap[`char.${s.speaker}.name`] || sp?.name || s.speaker : null
        const spRole = s.speaker ? locMap[`char.${s.speaker}.role`] || sp?.role || null : null
        lines.push({
          speaker_id: s.speaker,
          speaker_name: spName,
          speaker_role: spRole,
          text: locMap[key] || s.text,
          attrs: {},
          duration_ms: 2000,
        })
      } else if (s.kind === 'choice') {
        const key = `${node.full_name}.c${ci++}`
        choices.push({
          index: choices.length,
          text: locMap[key] || s.text,
          enabled: true,
          lock_reason: null,
          once: !s.sticky,
          is_fallback: s.fallback,
        })
      }
    }
    return {
      status: choices.length > 0 ? 'awaiting_choice' : 'ended',
      node: node.full_name,
      lines,
      rolls: [],
      events: [],
      state_diff: {},
      choices,
    }
  }
}

export const localEngine = new LocalBrowserEngine()

// --- Minimal client-side StorML & TOML parsers for Browser Mode ---

function parseSimpleStoryFile(file: string, text: string): StudioNode[] {
  const lines = text.split(/\r?\n/)
  const out: StudioNode[] = []
  let curParent: string | null = null
  let cur: { name: string; parent: string | null; rawLines: string[] } | null = null

  const flush = () => {
    if (!cur) return
    const full_name = cur.parent ? `${cur.parent}.${cur.name}` : cur.name
    const decorators: string[] = []
    const stmts: VisualStmt[] = []
    const preview: string[] = []
    for (let i = 1; i < cur.rawLines.length; i++) {
      const t = cur.rawLines[i].trim()
      if (!t || t.startsWith('//')) continue
      if (t.startsWith('@') && stmts.length === 0) {
        decorators.push(t.slice(1).split('(')[0].trim())
        continue
      }
      if (t.startsWith('> ')) {
        const txt = t.slice(2)
        stmts.push({ kind: 'line', speaker: null, text: txt, mood: '' })
        if (preview.length < 3) preview.push(txt)
      } else if (/^(\*|\+)\s*\[/.test(t)) {
        const sticky = t.startsWith('*')
        const m = /^[*+]\s*\[([^\]]+)\](.*)$/.exec(t)
        if (m) {
          const rest = m[2]
          const arrow = /(->|=>)\s*([A-Za-z0-9_.]+)/.exec(rest)
          stmts.push({
            kind: 'choice',
            sticky,
            text: m[1],
            cond: '',
            require: '',
            reason: '',
            fallback: rest.includes('@fallback'),
            target: arrow ? arrow[2] : '',
            call: arrow ? arrow[1] === '=>' : false,
            body: [],
          })
          if (preview.length < 3) preview.push(`${sticky ? '*' : '+'} ${m[1]}`)
        }
      } else if (/^(->|=>)\s*/.test(t)) {
        const call = t.startsWith('=>')
        stmts.push({ kind: 'divert', target: t.slice(2).trim(), call })
      } else if (/^#set\s+/.test(t)) {
        const m = /^#set\s+([^\s]+)\s*(=|\+=|-=)\s*(.+)$/.exec(t)
        if (m) stmts.push({ kind: 'set', path: m[1], op: m[2] as '=' | '+=' | '-=', value: m[3] })
      } else if (/^[A-Za-z0-9_]+(\s*\[[^\]]+\])?:\s*/.test(t)) {
        const idx = t.indexOf(':')
        const head = t.slice(0, idx).trim()
        const sp = head.split(/\s*\[/)[0].trim()
        const txt = t.slice(idx + 1).trim()
        stmts.push({ kind: 'line', speaker: sp, text: txt, mood: '' })
        if (preview.length < 3) preview.push(`${sp}: ${txt}`)
      } else {
        stmts.push({ kind: 'raw', source: t })
      }
    }
    out.push({
      full_name,
      name: cur.name,
      parent: cur.parent,
      file,
      is_entry: decorators.includes('entry'),
      is_hub: decorators.includes('hub'),
      is_push: decorators.includes('bubble') || decorators.includes('push'),
      has_issue: false,
      decorators,
      preview,
      stmts,
      source: `${cur.rawLines.join('\n').trimEnd()}\n`,
    })
  }

  for (const line of lines) {
    const h2 = /^##\s+([A-Za-z0-9_]+)/.exec(line.trim())
    const h1 = !h2 ? /^#\s+([A-Za-z0-9_]+)/.exec(line.trim()) : null
    if (h1) {
      flush()
      curParent = h1[1]
      cur = { name: h1[1], parent: null, rawLines: [line] }
    } else if (h2) {
      flush()
      cur = { name: h2[1], parent: curParent, rawLines: [line] }
    } else if (cur) {
      cur.rawLines.push(line)
    }
  }
  flush()
  return out
}

function extractSimpleEdges(node: StudioNode, existing: Set<string>): Array<Omit<StudioEdge, 'id'>> {
  const out: Array<Omit<StudioEdge, 'id'>> = []
  const parent = node.parent ?? node.name
  const resolve = (t: string) => (t.startsWith('.') ? `${parent}${t}` : t)
  for (const s of node.stmts) {
    if (s.kind === 'divert' && s.target !== 'END' && s.target !== 'RETURN') {
      const target = resolve(s.target)
      if (existing.has(target)) out.push({ source: node.full_name, target, label: '', call: s.call })
    } else if (s.kind === 'choice' && s.target && s.target !== 'END' && s.target !== 'RETURN') {
      const target = resolve(s.target)
      if (existing.has(target)) out.push({ source: node.full_name, target, label: s.text.slice(0, 26), call: s.call })
    }
  }
  return out
}

function parseSimpleLocaleToml(text: string): Record<string, string> {
  const map: Record<string, string> = {}
  let section = ''
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim()
    if (!line || line.startsWith('#')) continue
    if (line.startsWith('[') && line.endsWith(']')) {
      section = line.slice(1, -1).trim()
      continue
    }
    const eq = line.indexOf('=')
    if (eq < 0) continue
    const k = line.slice(0, eq).trim().replace(/^"|"$/g, '')
    let v = line.slice(eq + 1).trim()
    try {
      v = JSON.parse(v)
    } catch {
      v = v.replace(/^"|"$/g, '')
    }
    if (section.startsWith('characters.')) {
      const id = section.slice('characters.'.length)
      if (v) map[`char.${id}.${k}`] = v
    } else if (section === 'strings') {
      if (v) map[k] = v
    }
  }
  return map
}

function parseSimpleManifest(text: string) {
  const res = {
    name: '',
    entry: null as string | null,
    locale: null as string | null,
    strict: false,
    characters: {} as StudioProject['manifest']['characters'],
    skills: {} as StudioProject['manifest']['skills'],
    state: {} as Record<string, unknown>,
    game: {} as Record<string, unknown>,
    events: {} as Record<string, Record<string, string>>,
    rules: { dice_count: 1, dice_sides: 20, crit_success: 20, crit_failure: 1, lock_display: 'disabled' },
  }
  let section = ''
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim()
    if (!line || line.startsWith('#')) continue
    if (line.startsWith('[') && line.endsWith(']')) {
      section = line.slice(1, -1).trim()
      continue
    }
    const eq = line.indexOf('=')
    if (eq < 0) continue
    const k = line.slice(0, eq).trim()
    const vRaw = line.slice(eq + 1).trim()
    const strVal = vRaw.replace(/^"|"$/g, '')
    if (section === 'project') {
      if (k === 'name') res.name = strVal
      else if (k === 'entry') res.entry = strVal
      else if (k === 'locale') res.locale = strVal
      else if (k === 'strict') res.strict = vRaw === 'true'
    } else if (section.startsWith('characters.')) {
      const id = section.slice('characters.'.length)
      res.characters[id] ??= { name: id, role: null, portrait: null }
      if (k === 'name') res.characters[id].name = strVal
      else if (k === 'role') res.characters[id].role = strVal
    } else if (section === 'skills') {
      const lbl = /label\s*=\s*"([^"]+)"/.exec(vRaw)?.[1] ?? strVal
      const st = /base_stat\s*=\s*"([^"]+)"/.exec(vRaw)?.[1] ?? null
      res.skills[k] = { label: lbl, stat: st }
    } else if (section.startsWith('state.')) {
      const prefix = section.slice('state.'.length)
      res.state[`${prefix}.${k}`] = vRaw === 'true' ? true : vRaw === 'false' ? false : strVal
    }
  }
  return res
}
