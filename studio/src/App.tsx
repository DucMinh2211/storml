import '@xyflow/react/dist/style.css'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import {
  Background,
  Controls,
  MarkerType,
  MiniMap,
  ReactFlow,
  type Connection,
  type Edge,
  type Node,
  type NodeChange,
  type ReactFlowInstance,
  applyNodeChanges,
} from '@xyflow/react'
import {
  FolderOpen,
  Globe,
  Hammer,
  LayoutGrid,
  Moon,
  Network,
  Play,
  Plus,
  RefreshCw,
  Settings,
  Smartphone,
  Sun,
} from 'lucide-react'
import { isBrowserLocalMode, studioApi } from './api'
import { ConfigView } from './components/ConfigView'
import { Inspector } from './components/Inspector'
import { LocaleView } from './components/LocaleView'
import { PlaytestDrawer } from './components/PlaytestDrawer'
import { StoryNodeCard } from './components/StoryNode'
import { computeAutoLayout } from './layout'
import type { StudioProject } from './types'

type ViewTab = 'graph' | 'locale' | 'config'
const nodeTypes = { storyNode: StoryNodeCard }

export function App({ onSwitchMobile }: { onSwitchMobile?: () => void } = {}) {
  const [project, setProject] = useState<StudioProject | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [tab, setTab] = useState<ViewTab>('graph')
  const [theme, setTheme] = useState<'dark' | 'light'>('dark')
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [playNode, setPlayNode] = useState<string | null>(null)
  const [playOpen, setPlayOpen] = useState(false)
  const [diagOpen, setDiagOpen] = useState(false)
  const [search, setSearch] = useState('')
  const [fileFilter, setFileFilter] = useState<string>('__all__')
  const [groupFilter, setGroupFilter] = useState<string>('__all__')
  const [toast, setToast] = useState<string | null>(null)
  const [rfNodes, setRfNodes] = useState<Node[]>([])
  const [rfInstance, setRfInstance] = useState<ReactFlowInstance | null>(null)
  // New Node modal state
  const [newModalOpen, setNewModalOpen] = useState(false)
  const [newLevel, setNewLevel] = useState<'top' | 'sub'>('top')
  const [newId, setNewId] = useState('')
  const [newParent, setNewParent] = useState('')
  const [newFile, setNewFile] = useState('')
  const [newDecs, setNewDecs] = useState<string[]>([])
  const folderInputRef = useRef<HTMLInputElement>(null)

  const showToast = useCallback((msg: string) => {
    setToast(msg)
    window.setTimeout(() => setToast((cur) => (cur === msg ? null : cur)), 2800)
  }, [])

  useEffect(() => {
    document.documentElement.setAttribute('data-theme', theme)
  }, [theme])

  const openSubNodeModal = useCallback((parentName: string) => {
    setNewId('')
    setNewParent(parentName)
    setNewLevel('sub')
    setNewDecs([])
    setNewModalOpen(true)
  }, [])

  const syncGraph = useCallback(
    (proj: StudioProject, forceAuto = false) => {
      const auto = computeAutoLayout(proj.nodes, proj.edges)
      const nodes: Node[] = proj.nodes.map((n) => ({
        id: n.full_name,
        type: 'storyNode',
        position: !forceAuto && proj.layout[n.full_name] ? proj.layout[n.full_name] : auto[n.full_name] ?? { x: 0, y: 0 },
        data: { node: n, onAddSub: openSubNodeModal },
      }))
      setRfNodes(nodes)
    },
    [openSubNodeModal],
  )

  const load = useCallback(async () => {
    setError(null)
    try {
      const proj = await studioApi.getProject()
      setProject(proj)
      syncGraph(proj)
      // Default to first file automatically if project has multiple files & lots of nodes
      if (proj.files.length > 1 && proj.nodes.length > 20) {
        setFileFilter((cur) => (cur === '__all__' ? proj.files[0] : cur))
      }
    } catch (e) {
      setError((e as Error).message)
    }
  }, [syncGraph])

  useEffect(() => {
    void load()
  }, [load])

  // Top-level `# node` groups within the active file filter
  const groupsInScope = useMemo(() => {
    if (!project) return []
    return project.nodes
      .filter((n) => n.parent === null && (fileFilter === '__all__' || n.file === fileFilter))
      .map((n) => n.name)
  }, [project, fileFilter])

  // Reset group filter if it no longer exists in the selected file
  useEffect(() => {
    if (groupFilter !== '__all__' && !groupsInScope.includes(groupFilter)) {
      setGroupFilter('__all__')
    }
  }, [groupsInScope, groupFilter])

  const filteredNodes = useMemo(() => {
    const q = search.trim().toLowerCase()
    return rfNodes.filter((n) => {
      const sn = (n.data as { node: StudioProject['nodes'][number] }).node
      if (fileFilter !== '__all__' && sn.file !== fileFilter) return false
      if (groupFilter !== '__all__') {
        const top = sn.parent ?? sn.name
        if (top !== groupFilter) return false
      }
      if (!q) return true
      return (
        sn.full_name.toLowerCase().includes(q) ||
        sn.file.toLowerCase().includes(q) ||
        sn.preview.some((p) => p.toLowerCase().includes(q))
      )
    })
  }, [rfNodes, search, fileFilter, groupFilter])

  // Center view cleanly whenever user switches file or group
  useEffect(() => {
    if (rfInstance && tab === 'graph') {
      const t = window.setTimeout(() => {
        void rfInstance.fitView({ padding: 0.2, duration: 220 })
      }, 30)
      return () => window.clearTimeout(t)
    }
  }, [fileFilter, groupFilter, rfInstance, tab])

  const rfEdges: Edge[] = useMemo(() => {
    if (!project) return []
    const visible = new Set(filteredNodes.map((n) => n.id))
    const edgeColor = theme === 'dark' ? '#6aa6ff' : '#2563eb'
    const callColor = theme === 'dark' ? '#b794f4' : '#7c3aed'
    return project.edges
      .filter((e) => visible.has(e.source) && visible.has(e.target))
      .map((e) => ({
        id: e.id,
        source: e.source,
        target: e.target,
        label: e.label || undefined,
        animated: e.call,
        style: {
          stroke: e.call ? callColor : edgeColor,
          strokeDasharray: e.call ? '5 4' : undefined,
        },
        labelStyle: { fill: 'var(--text)', fontSize: 10 },
        labelBgStyle: { fill: 'var(--surface)', fillOpacity: 0.92 },
        markerEnd: { type: MarkerType.ArrowClosed, color: e.call ? callColor : edgeColor },
      }))
  }, [project, filteredNodes, theme])

  const onNodesChange = useCallback((changes: NodeChange[]) => {
    setRfNodes((nds) => applyNodeChanges(changes, nds))
  }, [])

  const persistPositions = useCallback(async (nodes: Node[]) => {
    const layout: Record<string, { x: number; y: number }> = {}
    for (const n of nodes) {
      layout[n.id] = { x: Math.round(n.position.x), y: Math.round(n.position.y) }
    }
    try {
      await studioApi.saveLayout(layout)
    } catch {
      // non-blocking
    }
  }, [])

  const onConnect = useCallback(
    async (conn: Connection) => {
      if (!conn.source || !conn.target) return
      try {
        const next = await studioApi.connectNodes(conn.source, conn.target)
        setProject(next)
        syncGraph(next)
        showToast(`Connected ${conn.source} -> ${conn.target}`)
      } catch (e) {
        showToast(`Connect failed: ${(e as Error).message}`)
      }
    },
    [syncGraph, showToast],
  )

  const handleAutoLayout = async () => {
    if (!project) return
    const visibleIds = new Set(filteredNodes.map((n) => n.id))
    const subNodes = project.nodes.filter((n) => visibleIds.has(n.full_name))
    const subEdges = project.edges.filter((e) => visibleIds.has(e.source) && visibleIds.has(e.target))
    const auto = computeAutoLayout(subNodes, subEdges)
    const nextNodes = rfNodes.map((n) => (auto[n.id] ? { ...n, position: auto[n.id] } : n))
    setRfNodes(nextNodes)
    await persistPositions(nextNodes)
    void rfInstance?.fitView({ padding: 0.2, duration: 220 })
    showToast('Auto-layout saved to .storml/layout.json')
  }

  const openNewNodeModal = () => {
    if (!project) return
    const curNode = project.nodes.find((n) => n.full_name === selectedId)
    const defaultFile = curNode?.file ?? (fileFilter !== '__all__' ? fileFilter : project.files[0] ?? 'story.storml.md')
    const defaultParent = curNode
      ? (curNode.parent ?? curNode.name)
      : groupFilter !== '__all__'
        ? groupFilter
        : project.nodes.find((n) => n.parent === null && n.file === defaultFile)?.name ?? ''
    setNewId('')
    setNewFile(defaultFile)
    setNewParent(defaultParent)
    setNewLevel(curNode || groupFilter !== '__all__' ? 'sub' : 'top')
    setNewDecs([])
    setNewModalOpen(true)
  }

  const handleCreateNode = async () => {
    if (!project) return
    const id = newId.trim()
    if (!id) {
      showToast('Node ID cannot be empty')
      return
    }
    const isSub = newLevel === 'sub' && newParent.trim().length > 0
    const parentNode = isSub ? project.nodes.find((n) => n.full_name === newParent) : null
    const targetFile = parentNode ? parentNode.file : newFile.trim() || project.files[0] || 'story.storml.md'
    const speaker = Object.keys(project.manifest.characters)[0] ?? 'hero'
    const decLines = newDecs.map((d) => `@${d}`).join('\n')
    const header = isSub ? `## ${id}` : `# ${id}`
    const src = `${header}\n${decLines ? `${decLines}\n` : ''}${speaker}: New dialogue line.\n-> END\n`
    const expectedFull = isSub ? `${newParent}.${id}` : id
    try {
      const next = await studioApi.saveNode({
        file: targetFile,
        parent: isSub ? newParent : null,
        source: src,
        create: true,
      })
      setProject(next)
      syncGraph(next)
      setSelectedId(expectedFull)
      setNewModalOpen(false)
      showToast(`Created ${header} (${expectedFull}) in ${targetFile}`)
    } catch (e) {
      showToast(`Error: ${(e as Error).message}`)
    }
  }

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
      syncGraph(next)
      showToast(`Saved ${fullName}`)
    } catch (e) {
      showToast(`Save error: ${(e as Error).message}`)
    }
  }

  const handleDeleteNode = async (fullName: string) => {
    try {
      const next = await studioApi.deleteNode(fullName)
      setProject(next)
      syncGraph(next)
      setSelectedId(null)
      showToast(`Deleted ${fullName}`)
    } catch (e) {
      showToast(`Delete error: ${(e as Error).message}`)
    }
  }

  const jumpToDiagnostic = (d: StudioProject['diagnostics'][number]) => {
    if (!project) return
    if (d.file === 'storml.toml') {
      setTab('config')
      setDiagOpen(false)
      showToast(`${d.code}: ${d.message}`)
      return
    }
    const targetNode =
      (d.node ? project.nodes.find((n) => n.full_name === d.node) : null) ??
      project.nodes.find((n) => n.file === d.file)
    if (!targetNode) {
      showToast(`${d.file}:${d.line} — ${d.message}`)
      return
    }
    setTab('graph')
    setPlayOpen(false)
    if (fileFilter !== '__all__' && fileFilter !== targetNode.file) {
      setFileFilter(targetNode.file)
    }
    if (groupFilter !== '__all__' && groupFilter !== (targetNode.parent ?? targetNode.name)) {
      setGroupFilter('__all__')
    }
    setSearch('')
    setSelectedId(targetNode.full_name)
    setDiagOpen(false)
    window.setTimeout(() => {
      void rfInstance?.fitView({
        nodes: [{ id: targetNode.full_name }],
        padding: 0.45,
        maxZoom: 1.15,
        duration: 300,
      })
    }, 60)
  }

  const handleOpenFolder = async () => {
    if ('showDirectoryPicker' in window) {
      try {
        const next = await studioApi.openDirectoryPicker()
        setProject(next)
        syncGraph(next)
        setSelectedId(null)
        showToast(`Opened folder: ${next.name} (direct save enabled)`)
      } catch (e) {
        if ((e as Error).name !== 'AbortError') {
          showToast(`Open folder failed: ${(e as Error).message}`)
        }
      }
    } else {
      folderInputRef.current?.click()
    }
  }

  const handleBuildIr = async () => {
    try {
      const res = await studioApi.buildIr()
      showToast(`Built story.ir.json (${res.nodes} nodes)`)
    } catch (e) {
      showToast(`Build failed: ${(e as Error).message}`)
    }
  }

  if (error) {
    return (
      <div className="app-shell" style={{ alignItems: 'center', justifyContent: 'center', gap: 12 }}>
        <div className="card" style={{ maxWidth: 460 }}>
          <h3>Cannot connect to StorML Studio API</h3>
          <p style={{ color: 'var(--muted)' }}>{error}</p>
          <p className="mono" style={{ color: 'var(--muted)' }}>
            Start backend: storml studio &lt;story-folder&gt; --port 7878
          </p>
          <button className="btn primary" onClick={() => void load()}>
            <RefreshCw size={13} /> Retry
          </button>
        </div>
      </div>
    )
  }

  if (!project) {
    return (
      <div className="app-shell" style={{ alignItems: 'center', justifyContent: 'center' }}>
        Loading StorML Studio…
      </div>
    )
  }

  const errCount = project.diagnostics.filter((d) => d.severity === 'error').length
  const warnCount = project.diagnostics.filter((d) => d.severity === 'warning').length
  const selectedNode = project.nodes.find((n) => n.full_name === selectedId) ?? null

  return (
    <div className="app-shell">
      <header className="topbar">
        <div className="topbar-left">
          <div className="brand">
            <span className="brand-dot" />
            StorML Studio
          </div>
          <span className="pill">{project.name}</span>
          <span className="pill">
            {filteredNodes.length}/{project.nodes.length} nodes
          </span>
          <button
            type="button"
            className={`pill ${errCount > 0 ? 'err' : warnCount > 0 ? 'warn' : 'ok'}`}
            style={{ cursor: 'pointer' }}
            onClick={() => setDiagOpen((v) => !v)}
            title="Show Errors & Warnings list (click an item to jump to its node)"
          >
            {errCount}E · {warnCount}W {diagOpen ? '▴' : '▾'}
          </button>
        </div>

        <div className="topbar-center">
          <button className={`btn ${tab === 'graph' ? 'active' : ''}`} onClick={() => setTab('graph')}>
            <Network size={13} /> Graph
          </button>
          <button className={`btn ${tab === 'locale' ? 'active' : ''}`} onClick={() => setTab('locale')}>
            <Globe size={13} /> Locale
          </button>
          <button className={`btn ${tab === 'config' ? 'active' : ''}`} onClick={() => setTab('config')}>
            <Settings size={13} /> Config
          </button>
        </div>

        <div className="topbar-right">
          {isBrowserLocalMode() && (
            <>
              <button className="btn" onClick={() => void handleOpenFolder()} title="Open a local StorML folder on your device">
                <FolderOpen size={13} /> Open Folder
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
                    syncGraph(next)
                    setSelectedId(null)
                    showToast(`Loaded folder: ${next.name}`)
                  }
                  e.target.value = ''
                }}
              />
            </>
          )}
          <button
            className={`btn ${playOpen ? 'active' : ''}`}
            onClick={() => {
              setPlayNode(selectedId ?? project.entry)
              setPlayOpen((v) => !v)
            }}
          >
            <Play size={13} /> Playtest
          </button>
          <button className="btn primary" onClick={() => void handleBuildIr()}>
            <Hammer size={13} /> Build IR
          </button>
          <button
            className="btn"
            onClick={() => setTheme((t) => (t === 'dark' ? 'light' : 'dark'))}
            title="Switch Dark / Light theme"
          >
            {theme === 'dark' ? <Sun size={13} /> : <Moon size={13} />}
            {theme === 'dark' ? 'Light' : 'Dark'}
          </button>
          {onSwitchMobile && (
            <button className="btn" onClick={onSwitchMobile} title="Preview Mobile UI">
              <Smartphone size={13} />
            </button>
          )}
        </div>
      </header>

      <main className="workspace">
        {tab === 'graph' && (
          <div className="graph-wrap">
            <div className="graph-toolbar">
              <select
                className="select"
                value={fileFilter}
                onChange={(e) => {
                  setFileFilter(e.target.value)
                  setGroupFilter('__all__')
                }}
                title="Filter graph by story file"
              >
                <option value="__all__">All Files ({project.nodes.length})</option>
                {project.files.map((f) => {
                  const cnt = project.nodes.filter((n) => n.file === f).length
                  return (
                    <option key={f} value={f}>
                      {f} ({cnt})
                    </option>
                  )
                })}
              </select>

              {groupsInScope.length > 1 && (
                <select
                  className="select"
                  value={groupFilter}
                  onChange={(e) => setGroupFilter(e.target.value)}
                  title="Filter graph by top-level # node group"
                >
                  <option value="__all__">All Groups ({groupsInScope.length})</option>
                  {groupsInScope.map((g) => {
                    const cnt = project.nodes.filter(
                      (n) => (fileFilter === '__all__' || n.file === fileFilter) && (n.parent ?? n.name) === g,
                    ).length
                    return (
                      <option key={g} value={g}>
                        # {g} ({cnt})
                      </option>
                    )
                  })}
                </select>
              )}

              <input
                className="input"
                placeholder="Search nodes…"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                style={{ width: 150 }}
              />
              <button className="btn primary" onClick={openNewNodeModal}>
                <Plus size={13} /> New Node
              </button>
              <button className="btn" onClick={() => void handleAutoLayout()}>
                <LayoutGrid size={13} /> Layout
              </button>
              <button className="btn" onClick={() => void load()} title="Reload from disk">
                <RefreshCw size={13} />
              </button>
            </div>
            <ReactFlow
              colorMode={theme}
              nodes={filteredNodes}
              edges={rfEdges}
              nodeTypes={nodeTypes}
              onInit={setRfInstance}
              onNodesChange={onNodesChange}
              onNodeDragStop={() => void persistPositions(rfNodes)}
              onNodeClick={(_, node) => {
                setSelectedId(node.id)
                setPlayOpen(false)
              }}
              onConnect={onConnect}
              fitView
            >
              <Background gap={20} size={1} color="var(--border)" />
              <Controls />
              <MiniMap
                nodeColor={theme === 'dark' ? '#6aa6ff' : '#2563eb'}
                maskColor={theme === 'dark' ? 'rgba(0,0,0,0.35)' : 'rgba(15,23,42,0.12)'}
              />
            </ReactFlow>
          </div>
        )}

        {tab === 'locale' && (
          <LocaleView
            project={project}
            onProjectUpdate={(next) => {
              setProject(next)
              syncGraph(next)
            }}
            onToast={showToast}
          />
        )}

        {tab === 'config' && (
          <ConfigView
            project={project}
            onProjectUpdate={(next) => {
              setProject(next)
              syncGraph(next)
            }}
            onToast={showToast}
          />
        )}

        {tab === 'graph' && selectedNode && !playOpen && (
          <Inspector
            node={selectedNode}
            project={project}
            diagnostics={project.diagnostics.filter((d) => d.file === selectedNode.file)}
            onSave={handleSaveNode}
            onDelete={handleDeleteNode}
            onPlay={(id) => {
              setPlayNode(id)
              setPlayOpen(true)
            }}
            onAddSub={openSubNodeModal}
            onClose={() => setSelectedId(null)}
          />
        )}

        {playOpen && (
          <PlaytestDrawer
            entryNode={playNode}
            langs={project.locales.langs}
            onClose={() => setPlayOpen(false)}
          />
        )}
      </main>

      {diagOpen && (
        <section className="diag-panel">
          <div className="diag-panel-head">
            <strong>
              Problems ({errCount} error{errCount === 1 ? '' : 's'}, {warnCount} warning{warnCount === 1 ? '' : 's'})
            </strong>
            <button type="button" className="btn" onClick={() => setDiagOpen(false)}>
              Close
            </button>
          </div>
          <div className="diag-panel-body">
            {project.diagnostics.length === 0 ? (
              <div style={{ color: 'var(--ok)', padding: '8px 4px' }}>
                ✓ No errors or warnings in this project.
              </div>
            ) : (
              project.diagnostics.map((d, i) => (
                <button
                  key={i}
                  type="button"
                  className="diag-row"
                  onClick={() => jumpToDiagnostic(d)}
                >
                  <span className={`pill ${d.severity === 'error' ? 'err' : 'warn'}`}>{d.code}</span>
                  <span className="diag-msg">
                    {d.message}
                    {d.help ? <span className="diag-help"> — {d.help}</span> : null}
                  </span>
                  <span className="diag-loc mono">
                    {d.node ? `# ${d.node} · ` : ''}
                    {d.file}:{d.line}
                  </span>
                </button>
              ))
            )}
          </div>
        </section>
      )}

      {newModalOpen && (
        <div className="modal-backdrop" onClick={() => setNewModalOpen(false)}>
          <div className="modal-card" onClick={(e) => e.stopPropagation()}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <strong style={{ fontSize: 14 }}>Create New Node</strong>
              <span style={{ fontSize: 11, color: 'var(--muted)' }}>StorML uses 2 levels: # and ##</span>
            </div>

            <div style={{ display: 'flex', gap: 6 }}>
              <button
                type="button"
                className={`btn ${newLevel === 'top' ? 'active' : ''}`}
                style={{ flex: 1, justifyContent: 'center' }}
                onClick={() => setNewLevel('top')}
              >
                # Top-level Node
              </button>
              <button
                type="button"
                className={`btn ${newLevel === 'sub' ? 'active' : ''}`}
                style={{ flex: 1, justifyContent: 'center' }}
                onClick={() => setNewLevel('sub')}
              >
                ## Sub-node (.sub)
              </button>
            </div>

            {newLevel === 'sub' ? (
              <label className="form-row">
                <span>Parent `#` Node</span>
                <select className="select" value={newParent} onChange={(e) => setNewParent(e.target.value)}>
                  {project.nodes
                    .filter((n) => n.parent === null)
                    .map((n) => (
                      <option key={n.full_name} value={n.full_name}>
                        # {n.full_name} ({n.file})
                      </option>
                    ))}
                </select>
              </label>
            ) : (
              <label className="form-row">
                <span>Target File (existing or new .storml.md)</span>
                <input
                  className="input"
                  list="studio-files-list"
                  value={newFile}
                  onChange={(e) => setNewFile(e.target.value)}
                />
                <datalist id="studio-files-list">
                  {project.files.map((f) => (
                    <option key={f} value={f} />
                  ))}
                </datalist>
              </label>
            )}

            <label className="form-row">
              <span>Node ID (letters, digits, `_`)</span>
              <input
                className="input mono"
                autoFocus
                placeholder={newLevel === 'sub' ? 'e.g. persuade, ask_hint' : 'e.g. temple_gate'}
                value={newId}
                onChange={(e) => setNewId(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') void handleCreateNode()
                  if (e.key === 'Escape') setNewModalOpen(false)
                }}
              />
            </label>

            <div className="form-row">
              <span>Decorators (optional)</span>
              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                {['entry', 'hub', 'bubble', 'push', 'once'].map((d) => {
                  const on = newDecs.includes(d)
                  return (
                    <button
                      key={d}
                      type="button"
                      className={`btn ${on ? 'active' : ''}`}
                      onClick={() => setNewDecs((prev) => (on ? prev.filter((x) => x !== d) : [...prev, d]))}
                    >
                      @{d}
                    </button>
                  )
                })}
              </div>
            </div>

            <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8, marginTop: 4 }}>
              <button className="btn" onClick={() => setNewModalOpen(false)}>
                Cancel
              </button>
              <button className="btn primary" onClick={() => void handleCreateNode()}>
                <Plus size={13} /> Create {newLevel === 'sub' ? `## ${newId || 'sub'}` : `# ${newId || 'node'}`}
              </button>
            </div>
          </div>
        </div>
      )}

      {toast && <div className="toast">{toast}</div>}
    </div>
  )
}
