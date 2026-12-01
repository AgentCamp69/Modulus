import { useMemo, useState } from "react";
import type { ProjectLayout } from "../build/protocol";

export interface SearchHit {
  path: string;
  line: number;
  column: number;
  preview: string;
}

interface SidebarProps {
  paths: string[];
  layout: ProjectLayout | null;
  active: string | null;
  dirty: ReadonlySet<string>;
  onOpen: (path: string) => void;
  onCreate: () => void;
  onRename: (path: string) => void;
  onDelete: (path: string) => void;
  onSearch: (query: string) => Promise<SearchHit[]>;
  onReveal: (hit: SearchHit) => void;
  onShowDependencies: () => void;
  onExport: () => void;
}

interface TreeNode {
  name: string;
  path: string;
  children: Map<string, TreeNode>;
  file: boolean;
}

function buildTree(paths: string[]): TreeNode {
  const root: TreeNode = { name: "", path: "", children: new Map(), file: false };
  for (const path of paths) {
    let node = root;
    const parts = path.split("/");
    parts.forEach((part, index) => {
      const childPath = parts.slice(0, index + 1).join("/");
      let child = node.children.get(part);
      if (!child) {
        child = { name: part, path: childPath, children: new Map(), file: index === parts.length - 1 };
        node.children.set(part, child);
      }
      node = child;
    });
  }
  return root;
}

function compactChildren(node: TreeNode): TreeNode {
  let current = node;
  while (!current.file && current.children.size === 1) {
    const [only] = current.children.values();
    if (!only || only.file) break;
    current = { ...only, name: `${current.name}/${only.name}` };
  }
  return current;
}

function sorted(node: TreeNode): TreeNode[] {
  return [...node.children.values()].sort((a, b) => Number(a.file) - Number(b.file) || a.name.localeCompare(b.name));
}

export function Sidebar(props: SidebarProps) {
  const { paths, layout, active, dirty, onOpen, onCreate, onRename, onDelete, onSearch, onReveal, onShowDependencies, onExport } = props;
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<SearchHit[] | null>(null);
  const tree = useMemo(() => buildTree(paths), [paths]);
  const metadataPath = layout ? `${layout.config.layout.resources}/fabric.mod.json` : null;

  const toggle = (path: string) => {
    setCollapsed((current) => {
      const next = new Set(current);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  };

  const renderNode = (raw: TreeNode, depth: number): React.ReactNode => {
    const node = compactChildren(raw);
    const indent = { paddingLeft: 10 + depth * 12 };
    if (node.file) {
      return (
        <button
          key={node.path}
          className={`tree-row ${node.path === active ? "active" : ""}`}
          style={indent}
          title={node.path}
          onClick={() => onOpen(node.path)}
          onContextMenu={(event) => {
            event.preventDefault();
            onRename(node.path);
          }}
        >
          <span className="kind">{node.name.endsWith(".java") ? "J" : node.name.endsWith(".json") ? "{}" : "·"}</span>
          <span>{node.name}</span>
          {dirty.has(node.path) && <span className="muted">●</span>}
        </button>
      );
    }
    const open = !collapsed.has(node.path);
    return (
      <div key={node.path}>
        <button className="tree-row directory" style={indent} onClick={() => toggle(node.path)}>
          <span className="kind">{open ? "▾" : "▸"}</span>
          <span>{node.name}</span>
        </button>
        {open && sorted(node).map((child) => renderNode(child, depth + 1))}
      </div>
    );
  };

  const runSearch = async () => {
    setHits(query.trim() ? await onSearch(query.trim()) : null);
  };

  return (
    <aside className="sidebar">
      <div className="sidebar-header">
        <span className="section-title" style={{ margin: 0 }}>
          Explorer
        </span>
        <span>
          <button className="ghost" title="New file" onClick={onCreate}>
            +
          </button>
          <button className="ghost" title="Rename selected file" disabled={!active} onClick={() => active && onRename(active)}>
            ✎
          </button>
          <button className="ghost" title="Delete selected file" disabled={!active} onClick={() => active && onDelete(active)}>
            −
          </button>
        </span>
      </div>
      <div className="search-box">
        <input
          placeholder="Search files and text (Enter)"
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            if (!event.target.value) setHits(null);
          }}
          onKeyDown={(event) => event.key === "Enter" && void runSearch()}
        />
      </div>
      <div className="tree">
        {hits === null ? (
          sorted(tree).map((node) => renderNode(node, 0))
        ) : hits.length === 0 ? (
          <div className="muted" style={{ padding: "4px 10px" }}>
            No matches.
          </div>
        ) : (
          hits.map((hit) => (
            <button key={`${hit.path}:${hit.line}:${hit.column}`} className="tree-row" onClick={() => onReveal(hit)} title={hit.path}>
              <span className="kind">{hit.line}</span>
              <span>
                <span className="muted">{hit.path.split("/").pop()} </span>
                <span className="mono">{hit.preview}</span>
              </span>
            </button>
          ))
        )}
      </div>
      <div className="sidebar-footer">
        {metadataPath && (
          <button className="ghost" style={{ textAlign: "left" }} onClick={() => onOpen(metadataPath)}>
            Fabric metadata · fabric.mod.json
          </button>
        )}
        <button className="ghost" style={{ textAlign: "left" }} onClick={() => onOpen("modulus.toml")}>
          Project settings · modulus.toml
        </button>
        <button className="ghost" style={{ textAlign: "left" }} onClick={onShowDependencies}>
          Dependencies
        </button>
        <button className="ghost" style={{ textAlign: "left" }} onClick={onExport}>
          Export project ZIP
        </button>
      </div>
    </aside>
  );
}
