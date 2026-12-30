import { useEffect, useMemo, useRef, useState } from 'react'
import { Code2, Layers, Play, Plus, Save, Sparkles, Trash2, X } from 'lucide-react'
import type { StudioDiagnostic, StudioNode, StudioProject, VisualStmt } from '../types'
import { serializeVisualNode, VisualBlockList } from './VisualBlockEditor'

interface Props {
  node: StudioNode
  project: StudioProject
  diagnostics: StudioDiagnostic[]
  onSave: (file: string, fullName: string, source: string) => Promise<void>
  onDelete: (fullName: string) => Promise<void>
  onPlay: (fullName: string) => void
  onAddSub: (parentFullName: string) => void
  onClose: () => void
}

interface Suggestion {
  insert: string
  label: string
  detail: string
  replaceStart: number
}

const DIRECTIVES = [
  ['#if ', 'Conditional branch'],
  ['#elif ', 'Else-if branch'],
  ['#else', 'Fallback branch'],
  ['#end', 'Close block'],
  ['#set ', 'Mutate state variable'],
  ['#emit ', 'Emit engine event'],
  ['#roll skill: ', 'BG3 active dice check'],
  ['#passive skill: ', 'BG3 passive check'],
  ['#interject', 'Companion interjection block'],
  ['#select ', 'Dynamic bark selector'],
  ['#when ', 'Interject condition'],
  ['#case', 'Select case'],
  ['#on success', 'Roll outcome branch'],
  ['#on failure', 'Roll outcome branch'],
  ['#on crit_success', 'Critical success branch'],
  ['#on crit_failure', 'Critical failure branch'],
  ['#require(', 'Locked choice requirement'],
]

const DECORATORS = [
  ['@entry', 'Story entry point'],
  ['@hub', 'Repeatable hub node'],
  ['@bubble(priority: 5, cooldown: 5)', 'Overhead speech bubble'],
  ['@push(channel: "subtitle", priority: 5)', 'Non-blocking subtitle push'],
  ['@once', 'Trigger push node only once'],
  ['@fallback', 'Fallback choice when others are gone'],
]

export function Inspector({ node, project, diagnostics, onSave, onDelete, onPlay, onAddSub, onClose }: Props) {
  const hasVisualAst = Array.isArray(node.stmts)
  const [editMode, setEditMode] = useState<'visual' | 'source'>(hasVisualAst ? 'visual' : 'source')
  const [decorators, setDecorators] = useState<string[]>(node.decorators)
  const [stmts, setStmts] = useState<VisualStmt[]>(node.stmts ?? [])
  const [visualDirty, setVisualDirty] = useState(false)
  const [source, setSource] = useState(node.source)
  const [cursor, setCursor] = useState(0)
  const [showSug, setShowSug] = useState(false)
  const [sugIdx, setSugIdx] = useState(0)
  const [saving, setSaving] = useState(false)
  const taRef = useRef<HTMLTextAreaElement>(null)

  useEffect(() => {
    setDecorators(node.decorators)
    setStmts(node.stmts ?? [])
    setVisualDirty(false)
    setSource(node.source)
    setShowSug(false)
    if (!Array.isArray(node.stmts)) {
      setEditMode('source')
    }
  }, [node.full_name, node.source, node.decorators, node.stmts])

  const characters = Object.keys(project.manifest.characters)
  const defaultSpeaker = characters[0] ?? 'hero'
  const effectiveSource =
    editMode === 'visual' && hasVisualAst && visualDirty ? serializeVisualNode(node, decorators, stmts) : source
  const dirty = effectiveSource.trim() !== node.source.trim()

  const suggestions: Suggestion[] = useMemo(() => {
    const before = source.slice(0, cursor)
    const lineStart = before.lastIndexOf('\n') + 1
    const line = before.slice(lineStart)
    const trimmed = line.trimStart()

    // 1. After `-> ` or `=> ` -> suggest targets
    const arrowMatch = /(?:->|=>)\s*([A-Za-z0-9_.]*)$/.exec(line)
    if (arrowMatch) {
      const q = arrowMatch[1].toLowerCase()
      const replaceStart = cursor - arrowMatch[1].length
      const parent = node.parent ?? node.name
      const items: Suggestion[] = [
        { insert: 'END', label: 'END', detail: 'End conversation', replaceStart },
        { insert: 'RETURN', label: 'RETURN', detail: 'Return from subroutine =>', replaceStart },
      ]
      for (const n of project.nodes) {
        const shortSub = n.parent === parent ? `.${n.name}` : n.full_name
        items.push({ insert: shortSub, label: shortSub, detail: n.file, replaceStart })
      }
      return items.filter((i) => i.label.toLowerCase().includes(q)).slice(0, 8)
    }

    // 2. After `skill:` -> suggest skills
    const skillMatch = /skill:\s*([A-Za-z0-9_]*)$/.exec(line)
    if (skillMatch) {
      const q = skillMatch[1].toLowerCase()
      const replaceStart = cursor - skillMatch[1].length
      return Object.entries(project.manifest.skills)
        .filter(([id]) => id.toLowerCase().includes(q))
        .map(([id, sk]) => ({ insert: id, label: id, detail: sk.label, replaceStart }))
        .slice(0, 8)
    }

    // 3. After `#emit ` -> suggest events
    const emitMatch = /#emit\s+([A-Za-z0-9_]*)$/.exec(line)
    if (emitMatch) {
      const q = emitMatch[1].toLowerCase()
      const replaceStart = cursor - emitMatch[1].length
      return Object.entries(project.manifest.events ?? {})
        .filter(([id]) => id.toLowerCase().includes(q))
        .map(([id, fields]) => {
          const sig = Object.keys(fields).map((k) => `${k}: `).join(', ')
          return { insert: `${id}(${sig})`, label: id, detail: `event(${sig})`, replaceStart }
        })
        .slice(0, 8)
    }

    // 4. After `@` -> suggest decorators
    const atMatch = /@([A-Za-z0-9_]*)$/.exec(line)
    if (atMatch) {
      const q = atMatch[1].toLowerCase()
      const replaceStart = cursor - atMatch[0].length
      return DECORATORS.filter(([k]) => k.toLowerCase().includes(q))
        .map(([insert, detail]) => ({ insert, label: insert, detail, replaceStart }))
        .slice(0, 8)
    }

    // 5. Line starts with `#` (not heading) -> directives
    const hashMatch = /^#([A-Za-z_]*)$/.exec(trimmed)
    if (hashMatch) {
      const q = hashMatch[1].toLowerCase()
      const replaceStart = cursor - hashMatch[0].length
      return DIRECTIVES.filter(([k]) => k.toLowerCase().includes(q))
        .map(([insert, detail]) => ({ insert, label: insert.trim(), detail, replaceStart }))
        .slice(0, 8)
    }

    // 6. Inside `#if`, `#elif`, `#set`, `#when`, `#require`, or `{...}` -> suggest state & game vars
    const inExpr =
      /#(?:if|elif|set|when|require)\b/.test(line) ||
      (line.lastIndexOf('{') > line.lastIndexOf('}'))
    if (inExpr) {
      const tokMatch = /([A-Za-z0-9_.]+)$/.exec(line)
      if (tokMatch) {
        const q = tokMatch[1].toLowerCase()
        const replaceStart = cursor - tokMatch[1].length
        const vars: Suggestion[] = []
        for (const [k, v] of Object.entries(project.manifest.state)) {
          vars.push({ insert: k, label: k, detail: `state = ${JSON.stringify(v)}`, replaceStart })
        }
        for (const [k, v] of Object.entries(project.manifest.game)) {
          vars.push({ insert: `game.${k}`, label: `game.${k}`, detail: `game mock = ${JSON.stringify(v)}`, replaceStart })
        }
        return vars.filter((v) => v.label.toLowerCase().includes(q)).slice(0, 8)
      }
    }

    // 7. Start of a plain line -> suggest speaker IDs
    const spMatch = /^([A-Za-z0-9_]+)$/.exec(trimmed)
    if (spMatch) {
      const q = spMatch[1].toLowerCase()
      const replaceStart = cursor - spMatch[1].length
      return Object.entries(project.manifest.characters)
        .filter(([id, c]) => id.toLowerCase().includes(q) || c.name.toLowerCase().includes(q))
        .map(([id, c]) => ({ insert: `${id}: `, label: `${id}:`, detail: c.name, replaceStart }))
        .slice(0, 8)
    }

    return []
  }, [source, cursor, node.name, node.parent, project])

  const applySuggestion = (s: Suggestion) => {
    const next = source.slice(0, s.replaceStart) + s.insert + source.slice(cursor)
    const nextPos = s.replaceStart + s.insert.length
    setSource(next)
    setShowSug(false)
    setSugIdx(0)
    requestAnimationFrame(() => {
      if (taRef.current) {
        taRef.current.focus()
        taRef.current.setSelectionRange(nextPos, nextPos)
        setCursor(nextPos)
      }
    })
  }

  const appendSnippet = (snippet: string) => {
    setSource((prev) => `${prev.trimEnd()}\n${snippet}\n`)
  }

  const handleSave = async () => {
    setSaving(true)
    try {
      await onSave(node.file, node.full_name, effectiveSource)
    } finally {
      setSaving(false)
    }
  }

  return (
    <aside className="drawer">
      <div className="drawer-header">
        <div>
          <div style={{ fontWeight: 700, fontSize: 13 }}>{node.full_name}</div>
          <div style={{ fontSize: 11, color: 'var(--muted)' }}>{node.file}</div>
        </div>
        <div style={{ display: 'flex', gap: 6 }}>
          <button
            className="btn"
            onClick={() => onAddSub(node.parent ?? node.name)}
            title={`Create ## sub-node under # ${node.parent ?? node.name}`}
          >
            <Plus size={13} /> Sub
          </button>
          <button className="btn" onClick={() => onPlay(node.full_name)} title="Playtest from this node">
            <Play size={13} /> Play
          </button>
          <button className="btn" onClick={onClose} title="Close">
            <X size={13} />
          </button>
        </div>
      </div>

      <div className="drawer-tabs">
        <button
          type="button"
          className={`btn ${editMode === 'visual' ? 'active' : ''}`}
          style={{ flex: 1, justifyContent: 'center' }}
          disabled={!hasVisualAst}
          title={hasVisualAst ? 'Visual Block Editor' : 'Restart `storml studio` server to enable Visual Blocks'}
          onClick={() => setEditMode('visual')}
        >
          <Layers size={13} /> Visual Blocks
        </button>
        <button
          type="button"
          className={`btn ${editMode === 'source' ? 'active' : ''}`}
          style={{ flex: 1, justifyContent: 'center' }}
          onClick={() => {
            if (editMode === 'visual' && hasVisualAst && visualDirty) {
              setSource(serializeVisualNode(node, decorators, stmts))
            }
            setEditMode('source')
          }}
        >
          <Code2 size={13} /> Source
        </button>
      </div>

      <div className="drawer-body">
        {!hasVisualAst && (
          <div className="pill warn">
            Restart `storml studio` in terminal to load updated backend for Visual Blocks.
          </div>
        )}
        {editMode === 'visual' && hasVisualAst ? (
          <>
            <div style={{ display: 'flex', alignItems: 'center', gap: 5, flexWrap: 'wrap' }}>
              <span style={{ fontSize: 11, color: 'var(--muted)', fontWeight: 600 }}>Tags:</span>
              {['entry', 'hub', 'bubble', 'push', 'once'].map((d) => {
                const on = decorators.includes(d)
                return (
                  <button
                    key={d}
                    type="button"
                    className={`btn ${on ? 'active' : ''}`}
                    style={{ padding: '2px 7px', fontSize: 11 }}
                    onClick={() => {
                      setDecorators((prev) => (on ? prev.filter((x) => x !== d) : [...prev, d]))
                      setVisualDirty(true)
                    }}
                  >
                    @{d}
                  </button>
                )
              })}
            </div>
            <VisualBlockList
              stmts={stmts}
              node={node}
              project={project}
              onChange={(next) => {
                setStmts(next)
                setVisualDirty(true)
              }}
            />
          </>
        ) : (
          <>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <span style={{ fontSize: 11, color: 'var(--muted)', fontWeight: 600 }}>Quick Insert</span>
              <span style={{ fontSize: 10.5, color: 'var(--muted)', display: 'flex', alignItems: 'center', gap: 4 }}>
                <Sparkles size={11} /> Ctrl+Space: suggest · Ctrl+S: save
              </span>
            </div>
            <div className="snippet-bar">
              <button className="btn" onClick={() => appendSnippet(`${defaultSpeaker}: New dialogue line.`)}>
                + Line
              </button>
              <button className="btn" onClick={() => appendSnippet(`> Narration line.`)}>
                + Narration
              </button>
              <button className="btn" onClick={() => appendSnippet(`* [Choice label] -> END`)}>
                + Choice
              </button>
              <button className="btn" onClick={() => appendSnippet(`#set flags.flag_name = true`)}>
                + #set
              </button>
              <button
                className="btn"
                onClick={() =>
                  appendSnippet(
                    `#if flags.flag_name\n  ${defaultSpeaker}: Condition met.\n#else\n  ${defaultSpeaker}: Otherwise.\n#end`,
                  )
                }
              >
                + #if
              </button>
              <button
                className="btn"
                onClick={() =>
                  appendSnippet(
                    `#roll skill: persuasion, dc: 12\n#on success\n  ${defaultSpeaker}: Success!\n#on failure\n  ${defaultSpeaker}: Failed.\n#end`,
                  )
                }
              >
                + #roll
              </button>
            </div>

            <div className="editor-wrap">
              <textarea
                ref={taRef}
                className="textarea"
                value={source}
                onChange={(e) => {
                  setSource(e.target.value)
                  setCursor(e.target.selectionStart)
                  setShowSug(true)
                  setSugIdx(0)
                }}
                onClick={(e) => setCursor((e.target as HTMLTextAreaElement).selectionStart)}
                onKeyUp={(e) => setCursor((e.target as HTMLTextAreaElement).selectionStart)}
                onKeyDown={(e) => {
                  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
                    e.preventDefault()
                    if (dirty && !saving) void handleSave()
                    return
                  }
                  if (e.ctrlKey && e.code === 'Space') {
                    e.preventDefault()
                    setShowSug(true)
                    setSugIdx(0)
                    return
                  }
                  if (showSug && suggestions.length > 0) {
                    if (e.key === 'ArrowDown') {
                      e.preventDefault()
                      setSugIdx((i) => (i + 1) % suggestions.length)
                    } else if (e.key === 'ArrowUp') {
                      e.preventDefault()
                      setSugIdx((i) => (i === 0 ? suggestions.length - 1 : i - 1))
                    } else if (e.key === 'Tab' || e.key === 'Enter') {
                      e.preventDefault()
                      applySuggestion(suggestions[Math.min(sugIdx, suggestions.length - 1)])
                    } else if (e.key === 'Escape') {
                      e.preventDefault()
                      setShowSug(false)
                    }
                  }
                }}
                rows={18}
                spellCheck={false}
                style={{ width: '100%', minHeight: 260 }}
              />

              {showSug && suggestions.length > 0 && (
                <div className="suggest-popup">
                  {suggestions.map((s, i) => (
                    <button
                      key={`${s.label}-${i}`}
                      type="button"
                      className={`suggest-item ${i === sugIdx ? 'active' : ''}`}
                      onMouseDown={(e) => {
                        e.preventDefault()
                        applySuggestion(s)
                      }}
                    >
                      <span className="mono">{s.label}</span>
                      <span className="suggest-detail">{s.detail}</span>
                    </button>
                  ))}
                </div>
              )}
            </div>
          </>
        )}

        {diagnostics.length > 0 && (
          <div className="card" style={{ borderColor: 'var(--warn)' }}>
            <h3>Diagnostics in {node.file}</h3>
            {diagnostics.map((d, i) => (
              <div key={i} style={{ marginBottom: 6, fontSize: 11.5 }}>
                <span className={`pill ${d.severity === 'error' ? 'err' : 'warn'}`}>{d.code}</span>{' '}
                <span>
                  L{d.line}: {d.message}
                </span>
              </div>
            ))}
          </div>
        )}

        <div style={{ display: 'flex', justifyContent: 'space-between', gap: 8 }}>
          <button
            className="btn danger"
            onClick={() => {
              if (confirm(`Delete node "${node.full_name}"?`)) {
                void onDelete(node.full_name)
              }
            }}
          >
            <Trash2 size={13} /> Delete Node
          </button>
          <button className="btn primary" onClick={handleSave} disabled={saving || !dirty}>
            <Save size={13} /> {saving ? 'Saving…' : dirty ? 'Save Node' : 'Saved'}
          </button>
        </div>
      </div>
    </aside>
  )
}
