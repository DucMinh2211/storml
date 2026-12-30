import { useEffect, useState } from 'react'
import { Plus, Save, Trash2 } from 'lucide-react'
import { studioApi } from '../api'
import type { CharacterInfo, SkillInfo, StudioProject } from '../types'

interface Props {
  project: StudioProject
  onProjectUpdate: (proj: StudioProject) => void
  onToast: (msg: string) => void
}

type Section = 'project' | 'characters' | 'skills' | 'state' | 'game' | 'events'

function parseScalar(raw: string): unknown {
  const s = raw.trim()
  if (s === 'true') return true
  if (s === 'false') return false
  if (/^-?\d+$/.test(s)) return Number.parseInt(s, 10)
  if (/^-?\d+\.\d+$/.test(s)) return Number.parseFloat(s)
  if (s.startsWith('[') && s.endsWith(']')) {
    try {
      return JSON.parse(s)
    } catch {
      return s
    }
  }
  return s
}

function formatScalar(v: unknown): string {
  if (typeof v === 'string') return v
  return JSON.stringify(v)
}

export function ConfigView({ project, onProjectUpdate, onToast }: Props) {
  const [section, setSection] = useState<Section>('characters')
  const [saving, setSaving] = useState(false)

  // Local editable copies
  const [name, setName] = useState(project.name)
  const [entry, setEntry] = useState(project.entry ?? '')
  const [locale, setLocale] = useState(project.locale ?? '')
  const [strict, setStrict] = useState(project.manifest.strict)
  const [diceCount, setDiceCount] = useState(project.manifest.rules.dice_count)
  const [diceSides, setDiceSides] = useState(project.manifest.rules.dice_sides)
  const [critSuccess, setCritSuccess] = useState(project.manifest.rules.crit_success)
  const [critFailure, setCritFailure] = useState(project.manifest.rules.crit_failure)
  const [lockDisplay, setLockDisplay] = useState(project.manifest.rules.lock_display)

  const [characters, setCharacters] = useState<Array<{ id: string } & CharacterInfo>>([])
  const [skills, setSkills] = useState<Array<{ id: string } & SkillInfo>>([])
  const [stateRows, setStateRows] = useState<Array<{ key: string; value: string }>>([])
  const [gameRows, setGameRows] = useState<Array<{ key: string; value: string }>>([])
  const [eventRows, setEventRows] = useState<Array<{ name: string; fields: string }>>([])

  useEffect(() => {
    setName(project.name)
    setEntry(project.entry ?? '')
    setLocale(project.locale ?? '')
    setStrict(project.manifest.strict)
    setDiceCount(project.manifest.rules.dice_count)
    setDiceSides(project.manifest.rules.dice_sides)
    setCritSuccess(project.manifest.rules.crit_success)
    setCritFailure(project.manifest.rules.crit_failure)
    setLockDisplay(project.manifest.rules.lock_display)

    setCharacters(Object.entries(project.manifest.characters).map(([id, c]) => ({ id, ...c })))
    setSkills(Object.entries(project.manifest.skills).map(([id, s]) => ({ id, ...s })))
    setStateRows(Object.entries(project.manifest.state).map(([key, v]) => ({ key, value: formatScalar(v) })))
    setGameRows(Object.entries(project.manifest.game).map(([key, v]) => ({ key, value: formatScalar(v) })))
    setEventRows(
      Object.entries(project.manifest.events ?? {}).map(([ev, fields]) => ({
        name: ev,
        fields: Object.entries(fields)
          .map(([k, t]) => `${k}: ${t}`)
          .join(', '),
      })),
    )
  }, [project])

  const handleSave = async () => {
    setSaving(true)
    try {
      const charMap: Record<string, CharacterInfo> = {}
      for (const c of characters) {
        if (c.id.trim()) {
          charMap[c.id.trim()] = {
            name: c.name,
            role: c.role?.trim() ? c.role : null,
            portrait: c.portrait?.trim() ? c.portrait : null,
          }
        }
      }
      const skillMap: Record<string, SkillInfo> = {}
      for (const s of skills) {
        if (s.id.trim()) {
          skillMap[s.id.trim()] = { label: s.label, stat: s.stat?.trim() ? s.stat : null }
        }
      }
      const stateMap: Record<string, unknown> = {}
      for (const r of stateRows) {
        if (r.key.trim()) stateMap[r.key.trim()] = parseScalar(r.value)
      }
      const gameMap: Record<string, unknown> = {}
      for (const r of gameRows) {
        if (r.key.trim()) gameMap[r.key.trim()] = parseScalar(r.value)
      }
      const eventMap: Record<string, Record<string, string>> = {}
      for (const ev of eventRows) {
        if (!ev.name.trim()) continue
        const fields: Record<string, string> = {}
        for (const pair of ev.fields.split(',').map((s) => s.trim()).filter(Boolean)) {
          const [k, t] = pair.split(':').map((s) => s.trim())
          if (k) fields[k] = t || 'str'
        }
        eventMap[ev.name.trim()] = fields
      }

      const next = await studioApi.saveManifest({
        project: { name, entry, locale, strict },
        rules: {
          dice_count: diceCount,
          dice_sides: diceSides,
          crit_success: critSuccess,
          crit_failure: critFailure,
          lock_display: lockDisplay,
        },
        characters: charMap,
        skills: skillMap,
        state: stateMap,
        game: gameMap,
        events: eventMap,
      })
      onProjectUpdate(next)
      onToast('Saved storml.toml')
    } catch (e) {
      onToast(`Save failed: ${(e as Error).message}`)
    } finally {
      setSaving(false)
    }
  }

  return (
    <div className="page-view">
      <div className="toolbar-row">
        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
          {(
            [
              ['characters', `Characters (${characters.length})`],
              ['skills', `Skills (${skills.length})`],
              ['state', `State (${stateRows.length})`],
              ['game', `Game (${gameRows.length})`],
              ['events', `Events (${eventRows.length})`],
              ['project', 'Project & Rules'],
            ] as Array<[Section, string]>
          ).map(([id, label]) => (
            <button
              key={id}
              className={`btn ${section === id ? 'active' : ''}`}
              onClick={() => setSection(id)}
            >
              {label}
            </button>
          ))}
        </div>

        <button className="btn primary" onClick={() => void handleSave()} disabled={saving}>
          <Save size={13} /> {saving ? 'Saving…' : 'Save storml.toml'}
        </button>
      </div>

      {section === 'project' && (
        <div className="card" style={{ maxWidth: 560, display: 'flex', flexDirection: 'column', gap: 10 }}>
          <h3>Project & Rules</h3>
          <label className="form-row">
            <span>Project Name</span>
            <input className="input" value={name} onChange={(e) => setName(e.target.value)} />
          </label>
          <label className="form-row">
            <span>Default Entry Node</span>
            <select className="select" value={entry} onChange={(e) => setEntry(e.target.value)}>
              <option value="">(auto)</option>
              {project.nodes.map((n) => (
                <option key={n.full_name} value={n.full_name}>
                  {n.full_name}
                </option>
              ))}
            </select>
          </label>
          <label className="form-row">
            <span>Source Locale</span>
            <input className="input" value={locale} onChange={(e) => setLocale(e.target.value)} placeholder="vi" />
          </label>
          <label className="form-row">
            <span>Strict Mode (undeclared vars = error)</span>
            <input type="checkbox" checked={strict} onChange={(e) => setStrict(e.target.checked)} />
          </label>
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
            <label className="form-row">
              <span>Dice Count</span>
              <input className="input" type="number" min={1} value={diceCount} onChange={(e) => setDiceCount(Number(e.target.value) || 1)} />
            </label>
            <label className="form-row">
              <span>Dice Sides</span>
              <input className="input" type="number" min={2} value={diceSides} onChange={(e) => setDiceSides(Number(e.target.value) || 20)} />
            </label>
            <label className="form-row">
              <span>Crit Success</span>
              <input className="input" type="number" value={critSuccess} onChange={(e) => setCritSuccess(Number(e.target.value))} />
            </label>
            <label className="form-row">
              <span>Crit Failure</span>
              <input className="input" type="number" value={critFailure} onChange={(e) => setCritFailure(Number(e.target.value))} />
            </label>
          </div>
          <label className="form-row">
            <span>Locked Choice Display</span>
            <select className="select" value={lockDisplay} onChange={(e) => setLockDisplay(e.target.value)}>
              <option value="disabled">disabled (greyed out with reason)</option>
              <option value="hidden">hidden</option>
            </select>
          </label>
        </div>
      )}

      {section === 'characters' && (
        <div className="table-scroll">
          <table className="locale-table">
            <thead>
              <tr>
                <th style={{ width: '18%' }}>ID</th>
                <th style={{ width: '28%' }}>Display Name</th>
                <th style={{ width: '32%' }}>Role</th>
                <th style={{ width: '16%' }}>Portrait</th>
                <th style={{ width: '6%' }} />
              </tr>
            </thead>
            <tbody>
              {characters.map((c, i) => (
                <tr key={i}>
                  <td>
                    <input
                      className="input mono"
                      style={{ width: '100%' }}
                      value={c.id}
                      onChange={(e) => setCharacters((prev) => prev.map((x, idx) => (idx === i ? { ...x, id: e.target.value } : x)))}
                    />
                  </td>
                  <td>
                    <input
                      className="input"
                      style={{ width: '100%' }}
                      value={c.name}
                      onChange={(e) => setCharacters((prev) => prev.map((x, idx) => (idx === i ? { ...x, name: e.target.value } : x)))}
                    />
                  </td>
                  <td>
                    <input
                      className="input"
                      style={{ width: '100%' }}
                      value={c.role ?? ''}
                      onChange={(e) => setCharacters((prev) => prev.map((x, idx) => (idx === i ? { ...x, role: e.target.value } : x)))}
                    />
                  </td>
                  <td>
                    <input
                      className="input"
                      style={{ width: '100%' }}
                      value={c.portrait ?? ''}
                      onChange={(e) => setCharacters((prev) => prev.map((x, idx) => (idx === i ? { ...x, portrait: e.target.value } : x)))}
                    />
                  </td>
                  <td>
                    <button className="btn danger" onClick={() => setCharacters((prev) => prev.filter((_, idx) => idx !== i))}>
                      <Trash2 size={13} />
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          <div style={{ padding: 10 }}>
            <button
              className="btn"
              onClick={() => setCharacters((prev) => [...prev, { id: 'npc_new', name: 'New Character', role: '', portrait: null }])}
            >
              <Plus size={13} /> Add Character
            </button>
          </div>
        </div>
      )}

      {section === 'skills' && (
        <div className="table-scroll">
          <table className="locale-table">
            <thead>
              <tr>
                <th style={{ width: '25%' }}>Skill ID</th>
                <th style={{ width: '40%' }}>Label</th>
                <th style={{ width: '28%' }}>Base Stat (optional)</th>
                <th style={{ width: '7%' }} />
              </tr>
            </thead>
            <tbody>
              {skills.map((s, i) => (
                <tr key={i}>
                  <td>
                    <input
                      className="input mono"
                      style={{ width: '100%' }}
                      value={s.id}
                      onChange={(e) => setSkills((prev) => prev.map((x, idx) => (idx === i ? { ...x, id: e.target.value } : x)))}
                    />
                  </td>
                  <td>
                    <input
                      className="input"
                      style={{ width: '100%' }}
                      value={s.label}
                      onChange={(e) => setSkills((prev) => prev.map((x, idx) => (idx === i ? { ...x, label: e.target.value } : x)))}
                    />
                  </td>
                  <td>
                    <input
                      className="input mono"
                      style={{ width: '100%' }}
                      value={s.stat ?? ''}
                      placeholder="charisma"
                      onChange={(e) => setSkills((prev) => prev.map((x, idx) => (idx === i ? { ...x, stat: e.target.value } : x)))}
                    />
                  </td>
                  <td>
                    <button className="btn danger" onClick={() => setSkills((prev) => prev.filter((_, idx) => idx !== i))}>
                      <Trash2 size={13} />
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          <div style={{ padding: 10 }}>
            <button
              className="btn"
              onClick={() => setSkills((prev) => [...prev, { id: 'new_skill', label: 'New Skill', stat: 'wisdom' }])}
            >
              <Plus size={13} /> Add Skill
            </button>
          </div>
        </div>
      )}

      {section === 'state' && (
        <div className="table-scroll">
          <table className="locale-table">
            <thead>
              <tr>
                <th style={{ width: '45%' }}>State Path (e.g. flags.met_moi)</th>
                <th style={{ width: '48%' }}>Default Value (bool / number / text / ["a"])</th>
                <th style={{ width: '7%' }} />
              </tr>
            </thead>
            <tbody>
              {stateRows.map((r, i) => (
                <tr key={i}>
                  <td>
                    <input
                      className="input mono"
                      style={{ width: '100%' }}
                      value={r.key}
                      onChange={(e) => setStateRows((prev) => prev.map((x, idx) => (idx === i ? { ...x, key: e.target.value } : x)))}
                    />
                  </td>
                  <td>
                    <input
                      className="input mono"
                      style={{ width: '100%' }}
                      value={r.value}
                      onChange={(e) => setStateRows((prev) => prev.map((x, idx) => (idx === i ? { ...x, value: e.target.value } : x)))}
                    />
                  </td>
                  <td>
                    <button className="btn danger" onClick={() => setStateRows((prev) => prev.filter((_, idx) => idx !== i))}>
                      <Trash2 size={13} />
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          <div style={{ padding: 10 }}>
            <button className="btn" onClick={() => setStateRows((prev) => [...prev, { key: 'flags.new_flag', value: 'false' }])}>
              <Plus size={13} /> Add State Variable
            </button>
          </div>
        </div>
      )}

      {section === 'game' && (
        <div className="table-scroll">
          <table className="locale-table">
            <thead>
              <tr>
                <th style={{ width: '45%' }}>Game Context Key (`game.&lt;key&gt;`)</th>
                <th style={{ width: '48%' }}>Mock Value (for CLI/Studio playtest)</th>
                <th style={{ width: '7%' }} />
              </tr>
            </thead>
            <tbody>
              {gameRows.map((r, i) => (
                <tr key={i}>
                  <td>
                    <input
                      className="input mono"
                      style={{ width: '100%' }}
                      value={r.key}
                      onChange={(e) => setGameRows((prev) => prev.map((x, idx) => (idx === i ? { ...x, key: e.target.value } : x)))}
                    />
                  </td>
                  <td>
                    <input
                      className="input mono"
                      style={{ width: '100%' }}
                      value={r.value}
                      onChange={(e) => setGameRows((prev) => prev.map((x, idx) => (idx === i ? { ...x, value: e.target.value } : x)))}
                    />
                  </td>
                  <td>
                    <button className="btn danger" onClick={() => setGameRows((prev) => prev.filter((_, idx) => idx !== i))}>
                      <Trash2 size={13} />
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          <div style={{ padding: 10 }}>
            <button className="btn" onClick={() => setGameRows((prev) => [...prev, { key: 'hour', value: '12' }])}>
              <Plus size={13} /> Add Game Context Var
            </button>
          </div>
        </div>
      )}

      {section === 'events' && (
        <div className="table-scroll">
          <table className="locale-table">
            <thead>
              <tr>
                <th style={{ width: '32%' }}>Event Name</th>
                <th style={{ width: '61%' }}>Fields (`arg: type, ...`)</th>
                <th style={{ width: '7%' }} />
              </tr>
            </thead>
            <tbody>
              {eventRows.map((ev, i) => (
                <tr key={i}>
                  <td>
                    <input
                      className="input mono"
                      style={{ width: '100%' }}
                      value={ev.name}
                      onChange={(e) => setEventRows((prev) => prev.map((x, idx) => (idx === i ? { ...x, name: e.target.value } : x)))}
                    />
                  </td>
                  <td>
                    <input
                      className="input mono"
                      style={{ width: '100%' }}
                      value={ev.fields}
                      placeholder="id: str, count: int?"
                      onChange={(e) => setEventRows((prev) => prev.map((x, idx) => (idx === i ? { ...x, fields: e.target.value } : x)))}
                    />
                  </td>
                  <td>
                    <button className="btn danger" onClick={() => setEventRows((prev) => prev.filter((_, idx) => idx !== i))}>
                      <Trash2 size={13} />
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          <div style={{ padding: 10 }}>
            <button className="btn" onClick={() => setEventRows((prev) => [...prev, { name: 'custom_event', fields: 'id: str' }])}>
              <Plus size={13} /> Add Event
            </button>
          </div>
        </div>
      )}
    </div>
  )
}
