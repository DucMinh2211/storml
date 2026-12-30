import { Handle, Position, type NodeProps } from '@xyflow/react'
import type { StudioNode } from '../types'

export type StoryNodeData = {
  node: StudioNode
  onAddSub?: (parentFullName: string) => void
}

export function StoryNodeCard({ data, selected }: NodeProps) {
  const { node, onAddSub } = data as StoryNodeData
  const cls = [
    'story-node',
    selected ? 'selected' : '',
    node.has_issue ? 'has-issue' : '',
  ]
    .filter(Boolean)
    .join(' ')

  const parentTarget = node.parent ?? node.name

  return (
    <div className={cls}>
      <Handle type="target" position={Position.Left} />
      <div className="story-node-header">
        <span className="story-node-title" title={node.full_name}>
          {node.parent ? `## ${node.name}` : `# ${node.name}`}
        </span>
        <div className="story-node-badges">
          {node.is_entry && <span className="badge entry">entry</span>}
          {node.is_hub && <span className="badge hub">hub</span>}
          {node.is_push && <span className="badge push">push</span>}
          {node.has_issue && <span className="badge issue">!</span>}
          {onAddSub && (
            <button
              type="button"
              className="node-sub-btn"
              title={`Add ## sub-node under # ${parentTarget}`}
              onClick={(e) => {
                e.stopPropagation()
                onAddSub(parentTarget)
              }}
            >
              +##
            </button>
          )}
        </div>
      </div>
      <div className="story-node-body">
        {node.preview.length === 0 ? (
          <div className="story-node-line" style={{ fontStyle: 'italic' }}>
            (empty node)
          </div>
        ) : (
          node.preview.map((line, i) => (
            <div key={i} className="story-node-line" title={line}>
              {line}
            </div>
          ))
        )}
        <div className="story-node-file">{node.file}</div>
      </div>
      <Handle type="source" position={Position.Right} />
    </div>
  )
}
