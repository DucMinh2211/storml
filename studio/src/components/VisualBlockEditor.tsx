import { ArrowDown, ArrowUp, Plus, Trash2 } from 'lucide-react'
import type { StudioNode, StudioProject, VisualStmt } from '../types'

/** Serializes structured VisualStmt blocks back into clean StorML source text. */
export function serializeVisualNode(node: StudioNode, decorators: string[], stmts: VisualStmt[]): string {
  const lines: string[] = []
  lines.push(node.parent ? `## ${node.name}` : `# ${node.name}`)
  for (const d of decorators) {
    lines.push(`@${d}`)
  }
  serializeStmts(stmts, 0, lines)
  return `${lines.join('\n')}\n`
}

function serializeStmts(stmts: VisualStmt[], indent: number, out: string[]) {
  const pad = '  '.repeat(indent)
  for (const s of stmts) {
    switch (s.kind) {
      case 'line': {
        if (!s.speaker) {
          out.push(`${pad}> ${s.text}`)
        } else {
          const mood = s.mood.trim() ? ` [mood: ${s.mood.trim()}]` : ''
          out.push(`${pad}${s.speaker}${mood}: ${s.text}`)
        }
        break
      }
      case 'choice': {
        const mk = s.sticky ? '*' : '+'
        let line = `${pad}${mk} [${s.text}]`
        if (s.cond.trim()) line += ` #if ${s.cond.trim()}`
        if (s.require.trim()) {
          const reason = s.reason.trim() ? `, reason: "${s.reason.trim().replace(/"/g, '\\"')}"` : ''
          line += ` #require(${s.require.trim()}${reason})`
        }
        if (s.fallback) line += ' @fallback'
        if (s.target.trim()) line += ` ${s.call ? '=>' : '->'} ${s.target.trim()}`
        out.push(line)
        if (s.body.length > 0) serializeStmts(s.body, indent + 1, out)
        break
      }
      case 'divert': {
        out.push(`${pad}${s.call ? '=>' : '->'} ${s.target.trim() || 'END'}`)
        break
      }
      case 'set': {
        out.push(`${pad}#set ${s.path.trim() || 'flags.x'} ${s.op} ${s.value.trim() || 'true'}`)
        break
      }
      case 'emit': {
        out.push(`${pad}#emit ${s.name.trim() || 'event'}(${s.args.trim()})`)
        break
      }
      case 'if': {
        s.branches.forEach((b, i) => {
          out.push(`${pad}${i === 0 ? '#if' : '#elif'} ${b.cond.trim() || 'true'}`)
          serializeStmts(b.body, indent + 1, out)
        })
        if (s.otherwise) {
          out.push(`${pad}#else`)
          serializeStmts(s.otherwise, indent + 1, out)
        }
        out.push(`${pad}#end`)
        break
      }
      case 'roll': {
        let head = `${pad}#roll skill: ${s.skill.trim() || 'persuasion'}, dc: ${s.dc.trim() || '12'}`
        if (s.advantage.trim()) head += `, advantage_if: ${s.advantage.trim()}`
        if (s.disadvantage.trim()) head += `, disadvantage_if: ${s.disadvantage.trim()}`
        if (s.bonus.trim()) head += `, bonus: ${s.bonus.trim()}`
        out.push(head)
        for (const b of s.branches) {
          out.push(`${pad}#on ${b.outcome}`)
          serializeStmts(b.body, indent + 1, out)
        }
        out.push(`${pad}#end`)
        break
      }
      case 'passive': {
        let head = `${pad}#passive skill: ${s.skill.trim() || 'insight'}, dc: ${s.dc.trim() || '12'}`
        if (s.bonus.trim()) head += `, bonus: ${s.bonus.trim()}`
        out.push(head)
        out.push(`${pad}#on success`)
        serializeStmts(s.success, indent + 1, out)
        if (s.failure.length > 0) {
          out.push(`${pad}#on failure`)
          serializeStmts(s.failure, indent + 1, out)
        }
        out.push(`${pad}#end`)
        break
      }
      case 'raw': {
        for (const l of s.source.split('\n')) {
          out.push(`${pad}${l}`)
        }
        break
      }
    }
  }
}

interface ListProps {
  stmts: VisualStmt[]
  node: StudioNode
  project: StudioProject
  onChange: (next: VisualStmt[]) => void
  compact?: boolean
}

export function VisualBlockList({ stmts, node, project, onChange, compact = false }: ListProps) {
  const charIds = Object.keys(project.manifest.characters)
  const skillIds = Object.keys(project.manifest.skills)
  const stateKeys = Object.keys(project.manifest.state)
  const eventNames = Object.keys(project.manifest.events ?? {})
  const parentName = node.parent ?? node.name

  const targetOptions = [
    'END',
    'RETURN',
    ...project.nodes.map((n) => (n.parent === parentName ? `.${n.name}` : n.full_name)),
  ]

  const updateAt = (idx: number, next: VisualStmt) => {
    onChange(stmts.map((s, i) => (i === idx ? next : s)))
  }

  const removeAt = (idx: number) => {
    onChange(stmts.filter((_, i) => i !== idx))
  }

  const moveAt = (idx: number, delta: -1 | 1) => {
    const target = idx + delta
    if (target < 0 || target >= stmts.length) return
    const copy = [...stmts]
    const [item] = copy.splice(idx, 1)
    copy.splice(target, 0, item)
    onChange(copy)
  }

  const addBlock = (kind: VisualStmt['kind']) => {
    const sp = charIds[0] ?? 'hero'
    const sk = skillIds[0] ?? 'persuasion'
    let item: VisualStmt
    switch (kind) {
      case 'line':
        item = { kind: 'line', speaker: sp, text: 'New dialogue line.', mood: '' }
        break
      case 'choice':
        item = {
          kind: 'choice',
          sticky: true,
          text: 'Choice text',
          cond: '',
          require: '',
          reason: '',
          fallback: false,
          target: 'END',
          call: false,
          body: [],
        }
        break
      case 'divert':
        item = { kind: 'divert', target: 'END', call: false }
        break
      case 'set':
        item = { kind: 'set', path: stateKeys[0] ?? 'flags.flag_name', op: '=', value: 'true' }
        break
      case 'emit':
        item = { kind: 'emit', name: eventNames[0] ?? 'event_name', args: '' }
        break
      case 'if':
        item = {
          kind: 'if',
          branches: [{ cond: stateKeys[0] ?? 'flags.flag_name', body: [{ kind: 'line', speaker: sp, text: 'Branch line.', mood: '' }] }],
          otherwise: null,
        }
        break
      case 'roll':
        item = {
          kind: 'roll',
          skill: sk,
          dc: '12',
          advantage: '',
          disadvantage: '',
          bonus: '',
          branches: [
            { outcome: 'success', body: [{ kind: 'line', speaker: sp, text: 'Success!', mood: '' }] },
            { outcome: 'failure', body: [{ kind: 'line', speaker: sp, text: 'Failed.', mood: '' }] },
          ],
        }
        break
      case 'passive':
        item = {
          kind: 'passive',
          skill: sk,
          dc: '12',
          bonus: '',
          success: [{ kind: 'line', speaker: null, text: '[Insight] You notice something.', mood: '' }],
          failure: [],
        }
        break
      default:
        item = { kind: 'raw', source: '' }
    }
    onChange([...stmts, item])
  }

  return (
    <div className="vblock-list">
      {stmts.map((s, idx) => (
        <div key={idx} className={`vblock vblock-${s.kind}`}>
          <div className="vblock-head">
            <span className="vblock-tag">
              {s.kind === 'line' ? (s.speaker ? 'LINE' : 'NARRATION') : s.kind.toUpperCase()}
            </span>
            <div style={{ display: 'flex', gap: 3 }}>
              <button type="button" className="icon-btn" onClick={() => moveAt(idx, -1)} disabled={idx === 0} title="Move up">
                <ArrowUp size={12} />
              </button>
              <button
                type="button"
                className="icon-btn"
                onClick={() => moveAt(idx, 1)}
                disabled={idx === stmts.length - 1}
                title="Move down"
              >
                <ArrowDown size={12} />
              </button>
              <button type="button" className="icon-btn danger" onClick={() => removeAt(idx)} title="Delete block">
                <Trash2 size={12} />
              </button>
            </div>
          </div>

          <div className="vblock-body">
            {s.kind === 'line' && (
              <>
                <div style={{ display: 'flex', gap: 6 }}>
                  <select
                    className="select"
                    style={{ flex: 1 }}
                    value={s.speaker ?? '__narr__'}
                    onChange={(e) =>
                      updateAt(idx, { ...s, speaker: e.target.value === '__narr__' ? null : e.target.value })
                    }
                  >
                    <option value="__narr__">(Narration)</option>
                    {charIds.map((id) => (
                      <option key={id} value={id}>
                        {id} — {project.manifest.characters[id].name}
                      </option>
                    ))}
                  </select>
                  {s.speaker && (
                    <input
                      className="input"
                      style={{ width: 100 }}
                      placeholder="mood"
                      value={s.mood}
                      onChange={(e) => updateAt(idx, { ...s, mood: e.target.value })}
                    />
                  )}
                </div>
                <textarea
                  className="input"
                  rows={2}
                  value={s.text}
                  onChange={(e) => updateAt(idx, { ...s, text: e.target.value })}
                />
              </>
            )}

            {s.kind === 'choice' && (
              <>
                <div style={{ display: 'flex', gap: 6 }}>
                  <select
                    className="select"
                    style={{ width: 88 }}
                    value={s.sticky ? 'sticky' : 'once'}
                    onChange={(e) => updateAt(idx, { ...s, sticky: e.target.value === 'sticky' })}
                  >
                    <option value="sticky">* Sticky</option>
                    <option value="once">+ Once</option>
                  </select>
                  <input
                    className="input"
                    style={{ flex: 1 }}
                    placeholder="Choice label…"
                    value={s.text}
                    onChange={(e) => updateAt(idx, { ...s, text: e.target.value })}
                  />
                </div>
                <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
                  <select
                    className="select"
                    style={{ width: 64 }}
                    value={s.call ? 'call' : 'jump'}
                    onChange={(e) => updateAt(idx, { ...s, call: e.target.value === 'call' })}
                  >
                    <option value="jump">{'->'}</option>
                    <option value="call">{'=>'}</option>
                  </select>
                  <select
                    className="select mono"
                    style={{ flex: 1 }}
                    value={s.target}
                    onChange={(e) => updateAt(idx, { ...s, target: e.target.value })}
                  >
                    <option value="">(no jump)</option>
                    {targetOptions.map((t) => (
                      <option key={t} value={t}>
                        {t}
                      </option>
                    ))}
                  </select>
                  <label style={{ fontSize: 11, display: 'flex', alignItems: 'center', gap: 3 }}>
                    <input
                      type="checkbox"
                      checked={s.fallback}
                      onChange={(e) => updateAt(idx, { ...s, fallback: e.target.checked })}
                    />
                    @fallback
                  </label>
                </div>
                <div style={{ display: 'flex', gap: 6 }}>
                  <input
                    className="input mono"
                    style={{ flex: 1 }}
                    placeholder="#if cond (optional)"
                    value={s.cond}
                    onChange={(e) => updateAt(idx, { ...s, cond: e.target.value })}
                  />
                  <input
                    className="input mono"
                    style={{ flex: 1 }}
                    placeholder="#require cond (optional)"
                    value={s.require}
                    onChange={(e) => updateAt(idx, { ...s, require: e.target.value })}
                  />
                </div>
                {s.require.trim() && (
                  <input
                    className="input"
                    placeholder="Lock reason shown when disabled…"
                    value={s.reason}
                    onChange={(e) => updateAt(idx, { ...s, reason: e.target.value })}
                  />
                )}
              </>
            )}

            {s.kind === 'divert' && (
              <div style={{ display: 'flex', gap: 6 }}>
                <select
                  className="select"
                  style={{ width: 92 }}
                  value={s.call ? 'call' : 'jump'}
                  onChange={(e) => updateAt(idx, { ...s, call: e.target.value === 'call' })}
                >
                  <option value="jump">{'-> Jump'}</option>
                  <option value="call">{'=> Call'}</option>
                </select>
                <select
                  className="select mono"
                  style={{ flex: 1 }}
                  value={s.target}
                  onChange={(e) => updateAt(idx, { ...s, target: e.target.value })}
                >
                  {targetOptions.map((t) => (
                    <option key={t} value={t}>
                      {t}
                    </option>
                  ))}
                </select>
              </div>
            )}

            {s.kind === 'set' && (
              <div style={{ display: 'flex', gap: 6 }}>
                <input
                  className="input mono"
                  list="vblock-state-keys"
                  style={{ flex: 1 }}
                  value={s.path}
                  onChange={(e) => updateAt(idx, { ...s, path: e.target.value })}
                />
                <select
                  className="select mono"
                  style={{ width: 58 }}
                  value={s.op}
                  onChange={(e) => updateAt(idx, { ...s, op: e.target.value as '=' | '+=' | '-=' })}
                >
                  <option value="=">=</option>
                  <option value="+=">+=</option>
                  <option value="-=">-=</option>
                </select>
                <input
                  className="input mono"
                  style={{ width: 90 }}
                  value={s.value}
                  onChange={(e) => updateAt(idx, { ...s, value: e.target.value })}
                />
              </div>
            )}

            {s.kind === 'emit' && (
              <div style={{ display: 'flex', gap: 6 }}>
                <input
                  className="input mono"
                  list="vblock-event-names"
                  style={{ width: 130 }}
                  value={s.name}
                  onChange={(e) => updateAt(idx, { ...s, name: e.target.value })}
                />
                <input
                  className="input mono"
                  style={{ flex: 1 }}
                  placeholder="arg: value, …"
                  value={s.args}
                  onChange={(e) => updateAt(idx, { ...s, args: e.target.value })}
                />
              </div>
            )}

            {s.kind === 'if' && (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                {s.branches.map((b, bi) => (
                  <div key={bi} className="vblock-branch">
                    <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
                      <span className="mono" style={{ fontWeight: 700, color: 'var(--purple)' }}>
                        {bi === 0 ? '#if' : '#elif'}
                      </span>
                      <input
                        className="input mono"
                        style={{ flex: 1 }}
                        value={b.cond}
                        onChange={(e) => {
                          const nextB = s.branches.map((x, j) => (j === bi ? { ...x, cond: e.target.value } : x))
                          updateAt(idx, { ...s, branches: nextB })
                        }}
                      />
                    </div>
                    <VisualBlockList
                      stmts={b.body}
                      node={node}
                      project={project}
                      compact
                      onChange={(body) => {
                        const nextB = s.branches.map((x, j) => (j === bi ? { ...x, body } : x))
                        updateAt(idx, { ...s, branches: nextB })
                      }}
                    />
                  </div>
                ))}
                {s.otherwise && (
                  <div className="vblock-branch">
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                      <span className="mono" style={{ fontWeight: 700, color: 'var(--purple)' }}>#else</span>
                      <button
                        type="button"
                        className="icon-btn danger"
                        onClick={() => updateAt(idx, { ...s, otherwise: null })}
                      >
                        <Trash2 size={11} />
                      </button>
                    </div>
                    <VisualBlockList
                      stmts={s.otherwise}
                      node={node}
                      project={project}
                      compact
                      onChange={(otherwise) => updateAt(idx, { ...s, otherwise })}
                    />
                  </div>
                )}
                <div style={{ display: 'flex', gap: 6 }}>
                  <button
                    type="button"
                    className="btn"
                    onClick={() =>
                      updateAt(idx, { ...s, branches: [...s.branches, { cond: 'true', body: [] }] })
                    }
                  >
                    + #elif
                  </button>
                  {!s.otherwise && (
                    <button
                      type="button"
                      className="btn"
                      onClick={() => updateAt(idx, { ...s, otherwise: [] })}
                    >
                      + #else
                    </button>
                  )}
                </div>
              </div>
            )}

            {s.kind === 'roll' && (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                <div style={{ display: 'flex', gap: 6 }}>
                  <select
                    className="select"
                    style={{ flex: 1 }}
                    value={s.skill}
                    onChange={(e) => updateAt(idx, { ...s, skill: e.target.value })}
                  >
                    {skillIds.map((sk) => (
                      <option key={sk} value={sk}>
                        {sk} ({project.manifest.skills[sk].label})
                      </option>
                    ))}
                  </select>
                  <input
                    className="input mono"
                    style={{ width: 64 }}
                    placeholder="DC"
                    value={s.dc}
                    onChange={(e) => updateAt(idx, { ...s, dc: e.target.value })}
                  />
                </div>
                {s.branches.map((b, bi) => (
                  <div key={bi} className="vblock-branch">
                    <span className="mono" style={{ fontWeight: 700, color: 'var(--warn)' }}>
                      #on {b.outcome}
                    </span>
                    <VisualBlockList
                      stmts={b.body}
                      node={node}
                      project={project}
                      compact
                      onChange={(body) => {
                        const nextB = s.branches.map((x, j) => (j === bi ? { ...x, body } : x))
                        updateAt(idx, { ...s, branches: nextB })
                      }}
                    />
                  </div>
                ))}
              </div>
            )}

            {s.kind === 'passive' && (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                <div style={{ display: 'flex', gap: 6 }}>
                  <select
                    className="select"
                    style={{ flex: 1 }}
                    value={s.skill}
                    onChange={(e) => updateAt(idx, { ...s, skill: e.target.value })}
                  >
                    {skillIds.map((sk) => (
                      <option key={sk} value={sk}>
                        {sk} ({project.manifest.skills[sk].label})
                      </option>
                    ))}
                  </select>
                  <input
                    className="input mono"
                    style={{ width: 64 }}
                    placeholder="DC"
                    value={s.dc}
                    onChange={(e) => updateAt(idx, { ...s, dc: e.target.value })}
                  />
                </div>
                <div className="vblock-branch">
                  <span className="mono" style={{ fontWeight: 700, color: 'var(--ok)' }}>#on success</span>
                  <VisualBlockList
                    stmts={s.success}
                    node={node}
                    project={project}
                    compact
                    onChange={(success) => updateAt(idx, { ...s, success })}
                  />
                </div>
              </div>
            )}

            {s.kind === 'raw' && (
              <textarea
                className="textarea"
                rows={4}
                value={s.source}
                onChange={(e) => updateAt(idx, { ...s, source: e.target.value })}
              />
            )}
          </div>
        </div>
      ))}

      <div className="snippet-bar">
        <button type="button" className="btn" onClick={() => addBlock('line')}>
          <Plus size={11} /> Line
        </button>
        <button type="button" className="btn" onClick={() => addBlock('choice')}>
          <Plus size={11} /> Choice
        </button>
        <button type="button" className="btn" onClick={() => addBlock('divert')}>
          <Plus size={11} /> Divert
        </button>
        <button type="button" className="btn" onClick={() => addBlock('set')}>
          <Plus size={11} /> #set
        </button>
        {!compact && (
          <>
            <button type="button" className="btn" onClick={() => addBlock('emit')}>
              <Plus size={11} /> #emit
            </button>
            <button type="button" className="btn" onClick={() => addBlock('if')}>
              <Plus size={11} /> #if
            </button>
            <button type="button" className="btn" onClick={() => addBlock('roll')}>
              <Plus size={11} /> #roll
            </button>
            <button type="button" className="btn" onClick={() => addBlock('passive')}>
              <Plus size={11} /> #passive
            </button>
          </>
        )}
      </div>

      <datalist id="vblock-state-keys">
        {stateKeys.map((k) => (
          <option key={k} value={k} />
        ))}
      </datalist>
      <datalist id="vblock-event-names">
        {eventNames.map((k) => (
          <option key={k} value={k} />
        ))}
      </datalist>
    </div>
  )
}
