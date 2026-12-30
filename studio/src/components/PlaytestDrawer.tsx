import { useEffect, useState } from 'react'
import { RotateCcw, Undo2, X } from 'lucide-react'
import { studioApi } from '../api'
import type { StepResult } from '../types'

interface Props {
  entryNode: string | null
  langs: string[]
  onClose: () => void
}

export function PlaytestDrawer({ entryNode, langs, onClose }: Props) {
  const [locale, setLocale] = useState<string>('')
  const [sessionId, setSessionId] = useState<string | null>(null)
  const [step, setStep] = useState<StepResult | null>(null)
  const [stateData, setStateData] = useState<Record<string, unknown>>({})
  const [error, setError] = useState<string | null>(null)

  const start = async (loc = locale) => {
    setError(null)
    try {
      const res = await studioApi.startSession({
        entry: entryNode ?? undefined,
        locale: loc || null,
      })
      setSessionId(res.session_id)
      setStep(res.step)
      const st = await studioApi.getState(res.session_id)
      setStateData(st.state)
    } catch (e) {
      setError((e as Error).message)
    }
  }

  useEffect(() => {
    void start(locale)
  }, [entryNode, locale])

  const choose = async (index: number) => {
    if (!sessionId) return
    try {
      const res = await studioApi.choose(sessionId, index)
      setStep(res.step)
      const st = await studioApi.getState(sessionId)
      setStateData(st.state)
    } catch (e) {
      setError((e as Error).message)
    }
  }

  const undo = async () => {
    if (!sessionId) return
    try {
      const res = await studioApi.undo(sessionId)
      setStep(res.step)
      const st = await studioApi.getState(sessionId)
      setStateData(st.state)
    } catch (e) {
      setError((e as Error).message)
    }
  }

  return (
    <aside className="drawer">
      <div className="drawer-header">
        <div>
          <div style={{ fontWeight: 700 }}>Playtest</div>
          <div style={{ fontSize: 11, color: 'var(--muted)' }}>
            Node: {step?.node ?? entryNode ?? '(entry)'}
          </div>
        </div>
        <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
          <select className="select" value={locale} onChange={(e) => setLocale(e.target.value)}>
            <option value="">Source</option>
            {langs.map((l) => (
              <option key={l} value={l}>
                {l}
              </option>
            ))}
          </select>
          <button className="btn" onClick={undo} title="Undo">
            <Undo2 size={13} />
          </button>
          <button className="btn" onClick={() => void start()} title="Restart">
            <RotateCcw size={13} />
          </button>
          <button className="btn" onClick={onClose} title="Close">
            <X size={13} />
          </button>
        </div>
      </div>

      <div className="drawer-body">
        {error && <div className="pill err">{error}</div>}

        {step?.rolls.map((r, i) => (
          <div key={i} className="pill warn">
            {r.passive ? 'Passive' : 'Roll'} {r.skill_label} DC {r.dc}: {r.chosen_die} + {r.bonus} = {r.total} ({r.outcome})
          </div>
        ))}

        {step?.lines.map((l, i) => (
          <div key={i} className="play-line">
            {l.speaker_name && (
              <div className="play-speaker">
                {l.speaker_name}
                {l.speaker_role ? <span style={{ fontWeight: 400, color: 'var(--muted)' }}> · {l.speaker_role}</span> : null}
              </div>
            )}
            <div>{l.text}</div>
          </div>
        ))}

        {step?.events.map((ev, i) => (
          <div key={i} className="pill">
            ⚡ emit {ev.name}({JSON.stringify(ev.args)})
          </div>
        ))}

        {step && step.choices.length > 0 && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 6, marginTop: 4 }}>
            {step.choices.map((c) => (
              <button
                key={c.index}
                className="play-choice"
                disabled={!c.enabled}
                onClick={() => void choose(c.index)}
              >
                {c.index + 1}. {c.text}
                {!c.enabled && c.lock_reason ? ` [LOCKED: ${c.lock_reason}]` : ''}
              </button>
            ))}
          </div>
        )}

        {step?.status === 'ended' && (
          <div style={{ color: 'var(--muted)', fontStyle: 'italic', textAlign: 'center', padding: 8 }}>
            — Dialogue ended —
          </div>
        )}

        <div className="card" style={{ marginTop: 'auto' }}>
          <h3>Live State</h3>
          <pre className="mono" style={{ margin: 0, maxHeight: 150, overflow: 'auto', color: 'var(--muted)' }}>
            {JSON.stringify(stateData, null, 2)}
          </pre>
        </div>
      </div>
    </aside>
  )
}
