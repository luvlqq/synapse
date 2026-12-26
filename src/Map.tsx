import { useMemo, useState, type KeyboardEvent } from "react"
import dagre from "@dagrejs/dagre"
import {
  Background,
  BaseEdge,
  Controls,
  MarkerType,
  Panel,
  ReactFlow,
  type Edge,
  type EdgeProps,
  type Node,
} from "@xyflow/react"
import { Network } from "lucide-react"
import { Cover } from "./Cover"
import type { MapCatalog } from "./discovery"
import { protocolName, type Selection } from "./types"
import "@xyflow/react/dist/style.css"
import "./map.css"

type Props = {
  catalog: MapCatalog
  compact: boolean
  selected: Selection | null
  owner: string
  kind: string
  select: (value: Selection | null) => void
}

function graph(catalog: MapCatalog, selected: Selection | null, steps: number, owner: string, kind: string) {
  const { services, contracts, links } = catalog
  const dense = catalog.preview && services.length > 6
  const width = dense ? 176 : 236,
    height = dense ? 48 : 76
  const byId = new Map(contracts.map((c) => [c.id, c]))
  const selectedService = selected?.type === "service" ? selected.id : null
  const contract = selected?.type === "contract" ? byId.get(selected.id) : null
  const owned = new Set(services.filter((s) => !owner || s.owner === owner).map((s) => s.id))
  const relations = links
    .map(({ contract, consumer }, i) => {
      const c = byId.get(contract)!
      const [source, target] = c.kind === "event" ? [c.provider, consumer] : [consumer, c.provider]
      return { c, source, target, consumer, id: String(i) }
    })
    .filter(({ c, source, target }) => (!kind || kind === c.kind) && (owned.has(source) || owned.has(target)))

  const visible = new Set<string>()
  if (selectedService && steps) {
    visible.add(selectedService)
    for (let i = 0; i < steps; i++) {
      const touching = relations.filter((r) => visible.has(r.source) || visible.has(r.target))
      touching.forEach((r) => visible.add(r.source).add(r.target))
    }
  } else {
    for (const id of owned) {
      if (!kind || contracts.some((c) => c.kind === kind && c.provider === id)) visible.add(id)
    }
    relations.forEach((r) => visible.add(r.source).add(r.target))
  }
  const active = relations.filter((r) => visible.has(r.source) && visible.has(r.target))
  const highlighted = new Set([contract?.provider, selectedService])
  const key = (id: string) => "service:" + id
  const layout = new dagre.graphlib.Graph({ multigraph: true }).setGraph(
    dense ? { nodesep: 16, ranksep: 74, edgesep: 10, rankdir: "LR" } : { nodesep: 44, ranksep: 100 },
  )
  for (const id of visible) layout.setNode(key(id), { width, height })
  for (const { source, target, id, c } of active) {
    // Keep the surroundings in place while inspecting one contract.
    layout.setEdge(
      key(source),
      key(target),
      { width: dense ? (c.kind === "external" ? 0 : 84) : 210, height: dense ? 18 : 26, labelpos: "c" },
      id,
    )
    if (contract?.id === c.id) highlighted.add(source).add(target)
  }
  dagre.layout(layout)

  const nodes: Node[] = services
    .filter((s) => visible.has(s.id))
    .map((s) => {
      const { x, y } = layout.node(key(s.id))
      const state = highlighted.has(s.id) ? "active" : contract ? "muted" : ""
      return {
        id: s.id,
        position: { x: x - width / 2, y: y - height / 2 },
        width,
        height,
        className: `map-card ${state} ${s.external ? "outside" : ""} ${dense ? "dense" : ""}`,
        data: {
          label: (
            <button type="button" className="map-service">
              {!dense && <Cover id={s.name} />}
              <span className="map-caption" title={`${s.name} · ${s.owner}`}>
                <strong>{s.name}</strong>
                <small>{s.owner}</small>
              </span>
            </button>
          ),
        },
      }
    })
  const theme = getComputedStyle(document.documentElement)
  const edges = active
    .filter((r) => !contract || r.c.id === contract.id)
    .map(({ source, target, consumer, c, id }) => {
      const color = theme
        .getPropertyValue(c.kind === "external" ? "--external" : c.kind === "event" ? "--event" : "--http")
        .trim()
      const name = c.name.length > 21 ? c.name.slice(0, 20) + "…" : c.name
      const protocol = protocolName[c.kind]
      return {
        id,
        source,
        target,
        type: "relation",
        label: dense
          ? c.kind === "external"
            ? undefined
            : protocol + (name.startsWith("Контрактов · ") ? " × " + name.split(" · ")[1] : "")
          : `${protocol} · ${name}`,
        className: `${c.kind}${contract && selected?.consumer === consumer ? " focused" : ""}`,
        markerEnd: { type: MarkerType.ArrowClosed, color, width: 13, height: 13 },
        data: {
          horizontal: dense,
          route: layout.edge(key(source), key(target), id),
          consumer,
          contract: c.id,
        },
        ariaRole: "button",
        ariaLabel: `${protocol} ${c.name}, от ${source} к ${target}`,
      } satisfies Edge
    })
  return { nodes, edges }
}

type Relation = Edge<{ horizontal?: boolean; route: dagre.GraphEdge; consumer: string; contract: string }>

function RelationEdge({ id, data, markerEnd, label, source, target }: EdgeProps<Relation>) {
  const { points, x, y } = data!.route
  let path = `M${points[0].x},${points[0].y}`
  for (let i = 1; i < points.length; i++) {
    const end = points[i],
      start = points[i - 1]
    const mid = (start.y + end.y) / 2
    path +=
      data!.horizontal && source !== target
        ? ` C${(start.x + end.x) / 2},${start.y} ${(start.x + end.x) / 2},${end.y} ${end.x},${end.y}`
        : source === target
          ? ` L${end.x},${end.y}`
          : ` C${start.x},${mid} ${end.x},${mid} ${end.x},${end.y}`
  }
  return (
    <BaseEdge
      id={id}
      path={path}
      markerEnd={markerEnd}
      label={label}
      labelX={x}
      labelY={y}
      labelBgPadding={[9, 6]}
      labelBgBorderRadius={13}
    />
  )
}

const edgeTypes = { relation: RelationEdge }
export function ServiceMap({ catalog, selected, owner, kind, select, compact }: Props) {
  const fitViewOptions = {
    padding: { x: "20px", y: catalog.preview && !selected ? "32px" : "70px" },
    maxZoom: 1.15,
  } as const
  const [radius, setRadius] = useState(0)
  const steps = selected?.type === "service" ? radius || (catalog.preview ? 1 : 0) : 0
  const { nodes, edges } = useMemo(
    () => graph(catalog, selected, steps, owner, kind),
    [catalog, selected, steps, owner, kind],
  )
  function overview() {
    setRadius(0)
    select(null)
  }
  function activate(event: KeyboardEvent, value: Selection) {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault()
      select(value)
    }
  }
  const relation = (edge: Relation): Selection => ({
    type: "contract",
    id: edge.data!.contract,
    consumer: edge.data!.consumer,
  })
  return (
    <div className="service-map">
      <ReactFlow
        key={JSON.stringify([compact, owner, kind, steps, selected?.type, selected?.id])}
        colorMode="dark"
        nodes={nodes}
        nodesFocusable={false}
        edges={edges.map((e) => ({
          ...e,
          domAttributes: { onKeyDown: (event) => activate(event, relation(e)) },
        }))}
        edgeTypes={edgeTypes}
        onNodeClick={(_, n) => select({ type: "service", id: n.id })}
        onEdgeClick={(_, e) => select(relation(e))}
        onPaneClick={overview}
        nodesDraggable={false}
        nodesConnectable={false}
        elementsSelectable={false}
        deleteKeyCode={null}
        minZoom={0.1}
        fitView
        fitViewOptions={fitViewOptions}
        aria-label="Карта сервисов"
        ariaLabelConfig={{
          "node.a11yDescription.default": "Нажмите Enter, чтобы открыть сервис",
          "edge.a11yDescription.default": "Нажмите Enter, чтобы открыть связь",
          "controls.ariaLabel": "Масштаб",
          "controls.zoomIn.ariaLabel": "Увеличить",
          "controls.zoomOut.ariaLabel": "Уменьшить",
          "controls.fitView.ariaLabel": "Вместить карту",
        }}
      >
        <Background gap={20} size={1.1} color="#ffffff20" />
        {!selected && !catalog.preview && (
          <Panel position="top-left" className="map-heading">
            <h2>Карта сервисов</h2>
          </Panel>
        )}
        {selected && (
          <Panel position="top-center" className="map-scope">
            <button onClick={overview}>
              <Network size={15} />
              Вся карта
            </button>
            {selected.type === "service" &&
              [1, 2].map((n) => (
                <button key={n} aria-pressed={steps === n} onClick={() => setRadius(n)}>
                  {n === 1 ? "1 шаг" : "2 шага"}
                </button>
              ))}
          </Panel>
        )}
        {!nodes.length && <div className="map-empty">По этим фильтрам нет сервисов</div>}
        <Panel position="bottom-left" className="map-legend">
          <span>{catalog.contracts.some((c) => c.kind === "grpc") ? "HTTP / gRPC" : "HTTP"}</span>
          <span>Событие</span>
          {catalog.contracts.some((c) => c.kind === "external") && <span className="outside">Внешняя</span>}
        </Panel>
        <Controls
          position="bottom-right"
          orientation="horizontal"
          showInteractive={false}
          fitViewOptions={fitViewOptions}
        />
      </ReactFlow>
    </div>
  )
}
