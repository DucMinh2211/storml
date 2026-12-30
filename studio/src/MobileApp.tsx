import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import {
  AlertTriangle,
  FolderOpen,
  Globe,
  ListTree,
  Monitor,
  Moon,
  PenLine,
  Play,
  Plus,
  RefreshCw,
  Settings,
  Sun,
} from 'lucide-react'
import { isBrowserLocalMode, studioApi } from './api'
import { ConfigView } from './components/ConfigView'
import { Inspector } from './components/Inspector'
import { LocaleView } from './components/LocaleView'
import { PlaytestDrawer } from './components/PlaytestDrawer'
import type { StudioProject } from './types'

type MobileTab = 'nodes' | 'edit' | 'locale' | 'play' | 'config'

interface Props {
  onSwitchDesktop?: () => void
}

export function MobileApp({ onSwitchDesktop }: Props) {
  const [project, setProject] = useState<StudioProject | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [tab, setTab] = useState<MobileTab>('nodes')
  const [theme, setTheme] = useState<'dark' | 'light'>('dark')
  const [fileFilter, setFileFilter] = useState<string>('__all__')
  const [search, setSearch] = useState('')
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [diagOpen, setDiagOpen] = useState(false)
  const [toast, setToast] = useState<string | null>(null)
  const folderInputRef = useRef<HTMLInputElement>(null)

  const showToast = useCallback((msg: string) => {
    setToast(msg)
    window.setTimeout(() => setToast((cur) => (cur === msg ? null : cur)), 2600)
  }, [])

  useEffect(() => {
    document.documentElement.setAttribute('data-theme', theme)
  }, [theme])

  const load = useCallback(async () => {
    setError(null)
    try {
      const proj = await studioApi.getProject()
      setProject(proj)
      setSelectedId((cur) => cur ?? proj.entry ?? proj.nodes[0]?.full_name ?? null)
    } catch (e) {
      setError((e as Error).message)
    }
  }, [])

  useEffect(() => {
    void load()
  }, [load])

  const filteredNodes = useMemo(() => {
    if (!project) return []
    const q = search.trim().toLowerCase()
    return project.nodes.filter((n) => {
      if (fileFilter !== '__all__' && n.file !== fileFilter) return false
      if (!q) return true
      return (
        n.full_name.toLowerCase().includes(q) ||
        n.preview.some((p) => p.toLowerCase().includes(q))
      )
    })
  }, [project, fileFilter, search])

  const handleSaveNode = async (file: string, fullName: string, source: string) => {
    const existing = project?.nodes.find((n) => n.full_name === fullName)
    try {
      const next = await studioApi.saveNode({
        file,
        full_name: fullName,
        parent: existing?.parent ?? null,
        source,
      })
      setProject(next)
      showToast(`Saved ${fullName}`)
    } catch (e) {
      showToast(`Save error: ${(e as Error).message}`)
    }
  }

  const handleDeleteNode = async (fullName: string) => {
    try {
      const next = await studioApi.deleteNode(fullName)
      setProject(next)
      setSelectedId(next.nodes[0]?.full_name ?? null)
      setTab('nodes')
      showToast(`Deleted ${fullName}`)
    } catch (e) {
      showToast(`Delete error: ${(e as Error).message}`)
    }
  }

  const handleQuickCreate = async (parentName?: string) => {
    if (!project) return
    const isSub = Boolean(parentName)
    const id = prompt(isSub ? `New ## sub-node under # ${parentName}:` : 'New # node ID:')?.trim()
    if (!id) return
    const parentNode = isSub ? project.nodes.find((n) => n.full_name === parentName) : null
    const file = parentNode?.file ?? (fileFilter !== '__all__' ? fileFilter : project.files[0] ?? 'story.storml.md')
    const sp = Object.keys(project.manifest.characters)[0] ?? 'hero'
    const header = isSub ? `## ${id}` : `# ${id}`
    const src = `${header}\n${sp}: New dialogue line.\n-> END\n`
    try {
      const next = await studioApi.saveNode({
        file,
        parent: isSub ? parentName : null,
        source: src,
        create: true,
      })
      setProject(next)
      setSelectedId(isSub ? `${parentName}.${id}` : id)
      setTab('edit')
      showToast(`Created ${header}`)
    } catch (e) {
      showToast(`Error: ${(e as Error).message}`)
    }
  }

  if (error) {
    return (
      <div className="mobile-shell" style={{ justifyContent: 'center', alignItems: 'center', padding: 20 }}>
        <div className="card" style={{ width: '100%' }}>
          <h3>StorML Studio Mobile</h3>
          <p style={{ color: 'var(--muted)' }}>{error}</p>
          <button className="btn primary" onClick={() => void load()}>
            <RefreshCw size={14} /> Retry
          </button>
        </div>
      </div>
    )
  }

  if (!project) {
    return (
      <div className="mobile-shell" style={{ justifyContent: 'center', alignItems: 'center' }}>
        Loading StorML Studio…
      </div>
    )
  }

  const errCount = project.diagnostics.filter((d) => d.severity === 'error').length
  const warnCount = project.diagnostics.filter((d) => d.severity === 'warning').length
  const selectedNode = project.nodes.find((n) => n.full_name === selectedId) ?? project.nodes[0] ?? null

  return (
    <div className="mobile-shell">
      <header className="mobile-header">
        <div className="brand" style={{ fontSize: 13 }}>
          <span className="brand-dot" />
          <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', maxWidth: 150 }}>
            {project.name}
          </span>
        </div>
        <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
          {isBrowserLocalMode() && (
            <>
              <button
                type="button"
                className="btn"
                style={{ padding: '4px 7px' }}
                title="Open local story folder"
                onClick={() => folderInputRef.current?.click()}
              >
                <FolderOpen size={14} />
              </button>
              <input
                ref={folderInputRef}
                type="file"
                multiple
                webkitdirectory=""
                style={{ display: 'none' }}
                onChange={async (e) => {
                  if (e.target.files && e.target.files.length > 0) {
                    const next = await studioApi.openFileList(e.target.files)
                    setProject(next)
                    setSelectedId(next.entry ?? next.nodes[0]?.full_name ?? null)
                    showToast(`Loaded: ${next.name}`)
                  }
                  e.target.value = ''
                }}
              />
            </>
          )}
          <button
            type="button"
            className={`pill ${errCount > 0 ? 'err' : warnCount > 0 ? 'warn' : 'ok'}`}
            onClick={() => setDiagOpen((v) => !v)}
          >
            <AlertTriangle size={11} style={{ verticalAlign: -1, marginRight: 3 }} />
            {errCount}E/{warnCount}W
          </button>
          <button
            type="button"
            className="btn"
            style={{ padding: '4px 7px' }}
            onClick={() => setTheme((t) => (t === 'dark' ? 'light' : 'dark'))}
          >
            {theme === 'dark' ? <Sun size={14} /> : <Moon size={14} />}
          </button>
          {onSwitchDesktop && (
            <button
              type="button"
              className="btn"
              style={{ padding: '4px 7px' }}
              onClick={onSwitchDesktop}
              title="Switch to Desktop Graph view"
            >
              <Monitor size={14} />
            </button>
          )}
        </div>
      </header>

      {diagOpen && (
        <div className="mobile-diag-sheet">
          {project.diagnostics.length === 0 ? (
            <div style={{ color: 'var(--ok)', padding: 8 }}>✓ No errors or warnings.</div>
          ) : (
            project.diagnostics.map((d, i) => (
              <button
                key={i}
                type="button"
                className="diag-row"
                onClick={() => {
                  setDiagOpen(false)
                  if (d.file === 'storml.toml') {
                    setTab('config')
                  } else if (d.node) {
                    setSelectedId(d.node)
                    setTab('edit')
                  }
                }}
              >
                <span className={`pill ${d.severity === 'error' ? 'err' : 'warn'}`}>{d.code}</span>
                <span className="diag-msg">{d.message}</span>
              </button>
            ))
          )}
        </div>
      )}

      <main className="mobile-main">
        {tab === 'nodes' && (
          <div className="mobile-nodes-view">
            <div style={{ display: 'flex', gap: 6 }}>
              <select
                className="select"
                style={{ flex: 1 }}
                value={fileFilter}
                onChange={(e) => setFileFilter(e.target.value)}
              >
                <option value="__all__">All Files ({project.nodes.length})</option>
                {project.files.map((f) => (
                  <option key={f} value={f}>
                    {f}
                  </option>
                ))}
              </select>
              <button className="btn primary" onClick={() => void handleQuickCreate()}>
                <Plus size={14} /> Node
              </button>
            </div>
            <input
              className="input"
              placeholder="Search nodes & dialogue…"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
            <div className="mobile-node-list">
              {filteredNodes.map((n) => (
                <div
                  key={n.full_name}
                  className={`mobile-node-item ${n.parent ? 'is-sub' : ''} ${n.full_name === selectedId ? 'active' : ''}`}
                  onClick={() => {
                    setSelectedId(n.full_name)
                    setTab('edit')
                  }}
                >
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                    <strong>{n.parent ? `## ${n.name}` : `# ${n.name}`}</strong>
                    <div style={{ display: 'flex', gap: 4 }}>
                      {n.is_entry && <span className="badge entry">entry</span>}
                      {n.is_hub && <span className="badge hub">hub</span>}
                      {n.is_push && <span className="badge push">push</span>}
                      {n.has_issue && <span className="badge issue">!</span>}
                      <button
                        type="button"
                        className="node-sub-btn"
                        onClick={(e) => {
                          e.stopPropagation()
                          void handleQuickCreate(n.parent ?? n.name)
                        }}
                      >
                        +##
                      </button>
                    </div>
                  </div>
                  {n.preview[0] && (
                    <div style={{ fontSize: 12, color: 'var(--muted)', marginTop: 3, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      {n.preview[0]}
                    </div>
                  )}
                </div>
              ))}
            </div>
          </div>
        )}

        {tab === 'edit' && selectedNode && (
          <div className="mobile-full-drawer">
            <Inspector
              node={selectedNode}
              project={project}
              diagnostics={project.diagnostics.filter((d) => d.file === selectedNode.file)}
              onSave={handleSaveNode}
              onDelete={handleDeleteNode}
              onPlay={(id) => {
                setSelectedId(id)
                setTab('play')
              }}
              onAddSub={(parent) => void handleQuickCreate(parent)}
              onClose={() => setTab('nodes')}
            />
          </div>
        )}

        {tab === 'locale' && (
          <LocaleView project={project} onProjectUpdate={setProject} onToast={showToast} />
        )}

        {tab === 'play' && (
          <div className="mobile-full-drawer">
            <PlaytestDrawer
              entryNode={selectedId ?? project.entry}
              langs={project.locales.langs}
              onClose={() => setTab('nodes')}
            />
          </div>
        )}

        {tab === 'config' && (
          <ConfigView project={project} onProjectUpdate={setProject} onToast={showToast} />
        )}
      </main>

      <nav className="mobile-nav">
        {(
          [
            ['nodes', 'Nodes', ListTree],
            ['edit', 'Edit', PenLine],
            ['locale', 'Locale', Globe],
            ['play', 'Play', Play],
            ['config', 'Config', Settings],
          ] as const
        ).map(([id, label, Icon]) => (
          <button
            key={id}
            type="button"
            className={`mobile-nav-btn ${tab === id ? 'active' : ''}`}
            onClick={() => setTab(id)}
          >
            <Icon size={18} />
            <span>{label}</span>
          </button>
        ))}
      </nav>

      {toast && <div className="toast" style={{ bottom: 68 }}>{toast}</div>}
    </div>
  )
}
