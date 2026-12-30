import { useMemo, useRef, useState } from 'react'
import { Download, Plus, Upload } from 'lucide-react'
import { studioApi } from '../api'
import type { StudioProject } from '../types'

interface Props {
  project: StudioProject
  onProjectUpdate: (proj: StudioProject) => void
  onToast: (msg: string) => void
}

export function LocaleView({ project, onProjectUpdate, onToast }: Props) {
  const [lang, setLang] = useState(project.locales.langs[0] ?? 'en')
  const [query, setQuery] = useState('')
  const [onlyMissing, setOnlyMissing] = useState(false)
  const [drafts, setDrafts] = useState<Record<string, string>>({})
  const fileRef = useRef<HTMLInputElement>(null)

  const currentMap = project.locales.entries[lang] ?? {}

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase()
    return project.locales.rows.filter((row) => {
      const val = drafts[row.key] ?? currentMap[row.key] ?? ''
      if (onlyMissing && val.trim().length > 0) return false
      if (!q) return true
      return (
        row.key.toLowerCase().includes(q) ||
        row.context.toLowerCase().includes(q) ||
        row.source.toLowerCase().includes(q) ||
        val.toLowerCase().includes(q)
      )
    })
  }, [project.locales.rows, currentMap, drafts, query, onlyMissing])

  const translatedCount = project.locales.rows.filter((r) => (currentMap[r.key] ?? '').trim().length > 0).length
  const totalCount = project.locales.rows.length
  const pct = totalCount === 0 ? 100 : Math.round((translatedCount * 100) / totalCount)

  const commitKey = async (key: string) => {
    const val = drafts[key]
    if (val === undefined || val === (currentMap[key] ?? '')) return
    try {
      const next = await studioApi.saveLocale(lang, { [key]: val })
      onProjectUpdate(next)
      setDrafts((prev) => {
        const copy = { ...prev }
        delete copy[key]
        return copy
      })
      onToast(`Saved [${lang}] ${key}`)
    } catch (e) {
      onToast(`Save failed: ${(e as Error).message}`)
    }
  }

  const handleAddLang = async () => {
    const code = prompt('Enter new language code (e.g. en, ja, fr, ko):', 'ja')?.trim().toLowerCase()
    if (!code) return
    try {
      const next = await studioApi.saveLocale(code, {})
      onProjectUpdate(next)
      setLang(code)
      onToast(`Created locales/${code}.toml`)
    } catch (e) {
      onToast(`Error: ${(e as Error).message}`)
    }
  }

  const handleExport = async (format: 'csv' | 'po') => {
    try {
      const res = await studioApi.exportLocale(lang, format)
      const blob = new Blob([res.content], { type: 'text/plain;charset=utf-8' })
      const url = URL.createObjectURL(blob)
      const a = document.createElement('a')
      a.href = url
      a.download = res.filename
      a.click()
      URL.revokeObjectURL(url)
      onToast(`Exported ${res.filename}`)
    } catch (e) {
      onToast(`Export failed: ${(e as Error).message}`)
    }
  }

  const handleImportFile = async (file: File) => {
    const format: 'csv' | 'po' = file.name.endsWith('.po') || file.name.endsWith('.pot') ? 'po' : 'csv'
    try {
      const content = await file.text()
      const next = await studioApi.importLocale(lang, format, content)
      onProjectUpdate(next)
      setDrafts({})
      onToast(`Imported ${file.name} into locales/${lang}.toml`)
    } catch (e) {
      onToast(`Import failed: ${(e as Error).message}`)
    }
  }

  return (
    <div className="page-view">
      <div className="toolbar-row">
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <strong>Locale:</strong>
          <select
            className="select"
            value={lang}
            onChange={(e) => {
              setLang(e.target.value)
              setDrafts({})
            }}
          >
            {(project.locales.langs.length > 0 ? project.locales.langs : ['en']).map((l) => (
              <option key={l} value={l}>
                {l}
              </option>
            ))}
          </select>
          <button className="btn" onClick={handleAddLang}>
            <Plus size={13} /> New Language
          </button>
          <span className={`pill ${pct === 100 ? 'ok' : 'warn'}`}>
            {translatedCount}/{totalCount} ({pct}%)
          </span>
          <input
            className="input"
            placeholder="Filter keys, source, translation…"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            style={{ width: 240 }}
          />
          <label style={{ display: 'flex', alignItems: 'center', gap: 4, cursor: 'pointer' }}>
            <input type="checkbox" checked={onlyMissing} onChange={(e) => setOnlyMissing(e.target.checked)} />
            Untranslated only
          </label>
        </div>

        <div style={{ display: 'flex', gap: 6 }}>
          <button className="btn" onClick={() => handleExport('csv')}>
            <Download size={13} /> Export CSV
          </button>
          <button className="btn" onClick={() => handleExport('po')}>
            <Download size={13} /> Export .po
          </button>
          <button className="btn primary" onClick={() => fileRef.current?.click()}>
            <Upload size={13} /> Import CSV / .po
          </button>
          <input
            ref={fileRef}
            type="file"
            accept=".csv,.po,.pot"
            style={{ display: 'none' }}
            onChange={(e) => {
              const f = e.target.files?.[0]
              if (f) void handleImportFile(f)
              e.target.value = ''
            }}
          />
        </div>
      </div>

      <div className="table-scroll">
        <table className="locale-table">
          <thead>
            <tr>
              <th style={{ width: '20%' }}>Key</th>
              <th style={{ width: '16%' }}>Context</th>
              <th style={{ width: '32%' }}>Source</th>
              <th style={{ width: '32%' }}>Translation ({lang})</th>
            </tr>
          </thead>
          <tbody>
            {filtered.map((row) => {
              const val = drafts[row.key] ?? currentMap[row.key] ?? ''
              return (
                <tr key={row.key}>
                  <td className="mono">{row.key}</td>
                  <td style={{ color: 'var(--muted)' }}>{row.context}</td>
                  <td>{row.source}</td>
                  <td>
                    <input
                      className="input"
                      style={{ width: '100%' }}
                      value={val}
                      placeholder="(untranslated)"
                      onChange={(e) => setDrafts((prev) => ({ ...prev, [row.key]: e.target.value }))}
                      onBlur={() => void commitKey(row.key)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') {
                          ;(e.target as HTMLInputElement).blur()
                        }
                      }}
                    />
                  </td>
                </tr>
              )
            })}
          </tbody>
        </table>
      </div>
    </div>
  )
}
