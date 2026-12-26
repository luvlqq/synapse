import { useState, useRef, useEffect } from "react"
import { createRoot } from "react-dom/client"
import { invoke } from "@tauri-apps/api/core"
import { open } from "@tauri-apps/plugin-dialog"
import {
  ArrowRight,
  History,
  Star,
  Library,
  ChevronDown,
  ChevronsLeft,
  ChevronsRight,
  FileText,
  FolderOpen,
  FolderSearch,
  GitBranch,
  Globe,
  Users,
  Radio,
  RefreshCw,
  Search,
  Info,
  Waypoints,
  X,
} from "lucide-react"
import type { Hit, Selection, Snapshot } from "./types"
import { ServiceMap } from "./Map"
import { Cover } from "./Cover"
import { Analysis } from "./Analysis"
import { Details } from "./Details"
import { readProjects, changeProject, rememberCatalog, historyTemporary } from "./history"
import "./ui.css"
import "./history.css"

function Brand() {
  return (
    <div className="brand">
      <img src="/icon.svg" width="32" alt="" />
      Synapse
    </div>
  )
}

function Welcome({
  connect,
  busy,
  error,
  notify,
}: {
  connect: (path: string, branch: string) => void
  notify: (message: string) => void
  busy: boolean
  error: string
}) {
  const [analysis, setAnalysis] = useState<string | null>(null)
  const [projects, setProjects] = useState(readProjects)
  const [branch, setBranch] = useState("main")
  const [path, setPath] = useState("")
  function analyze(root = "") {
    notify("")
    setAnalysis(root)
  }
  async function choose() {
    try {
      const folder = await open({ directory: true, multiple: false, title: "Корневая папка каталога" })
      if (folder) {
        setPath(folder)
        notify("")
      }
    } catch (e) {
      notify(String(e))
    }
  }
  return (
    <main className="welcome">
      <Brand />
      <section className={path ? "setup" : "project-library"}>
        <h1>{path ? "Открыть каталог" : "Проекты"}</h1>
        {error && <p role="alert">{error}</p>}
        {path ? (
          <form
            onSubmit={(e) => {
              e.preventDefault()
              connect(path, branch.trim())
            }}
          >
            <button type="button" disabled={busy} className="row border" onClick={choose} title={path}>
              <FolderOpen size={19} />
              {path.split("/").pop()}
            </button>
            <label>
              Основная ветка
              <input
                autoFocus
                required
                disabled={busy}
                value={branch}
                onChange={(e) => setBranch(e.target.value)}
              />
            </label>
            <button disabled={busy || !branch.trim()} className="primary">
              Открыть каталог
            </button>
            <button
              type="button"
              disabled={busy}
              className="back"
              onClick={() => {
                setPath("")
                notify("")
              }}
            >
              Назад
            </button>
          </form>
        ) : (
          <>
            <div className="project-actions">
              <button disabled={busy} onClick={choose}>
                <span className="project-icon">
                  <FolderOpen />
                </span>
                <span>
                  Открыть каталог<small>Папка с catalog.yaml</small>
                </span>
                <ArrowRight size={20} />
              </button>
              <button disabled={busy} onClick={() => analyze()}>
                <span className="project-icon source">
                  <FolderSearch />
                </span>
                <span>
                  Анализ проектов<small>Карта по коду и промпт</small>
                </span>
                <ArrowRight size={20} />
              </button>
            </div>
            {historyTemporary() && (
              <p role="alert">Хранилище недоступно. История сохранится только до закрытия окна.</p>
            )}
            {!projects.length && (
              <div className="project-empty">
                <History size={24} />
                <div>
                  <strong>Недавние проекты</strong>
                  <small>Здесь появятся открытые каталоги и папки с исходниками.</small>
                </div>
              </div>
            )}
            {[true, false].map((starred) => {
              const rows = projects.filter((p) => p.starred === starred)
              return (
                rows.length > 0 && (
                  <section key={String(starred)}>
                    <h2>{starred ? "Избранное" : "Недавние"}</h2>
                    {rows.map((project) => {
                      const { name, root, branch, opened } = project
                      const label = name + " · " + (branch ?? "Анализ") + " · " + root
                      const star = starred ? "Убрать из избранного" : "В избранное"
                      const date = new Date(opened)
                      return (
                        <div key={JSON.stringify([root, branch])} className="project-row">
                          <button
                            disabled={busy}
                            className="project-open"
                            title={label}
                            onClick={() => (branch === null ? analyze(root) : connect(root, branch))}
                          >
                            <span className={branch === null ? "project-icon source" : "project-icon"}>
                              {branch === null ? <FolderSearch /> : <FolderOpen />}
                            </span>
                            <span>
                              <strong>{name}</strong>
                              <small>{root}</small>
                            </span>
                            <span>
                              {branch === null ? (
                                "Анализ"
                              ) : (
                                <>
                                  <GitBranch size={14} /> {branch}
                                </>
                              )}
                            </span>
                            <time dateTime={date.toISOString()} title={date.toLocaleString("ru-RU")}>
                              {date.toLocaleDateString("ru-RU", {
                                day: "numeric",
                                month: "short",
                                year: "numeric",
                              })}
                            </time>
                          </button>
                          <button
                            disabled={busy}
                            className="project-option"
                            title={star}
                            aria-label={star + " · " + label}
                            aria-pressed={starred}
                            onClick={() => setProjects(changeProject(project, "star"))}
                          >
                            <Star size={18} fill={starred ? "currentColor" : "none"} />
                          </button>
                          <button
                            disabled={busy}
                            className="project-option"
                            title="Убрать из истории"
                            aria-label={"Убрать из истории · " + label}
                            onClick={() => setProjects(changeProject(project, "forget"))}
                          >
                            <X size={18} />
                          </button>
                        </div>
                      )
                    })}
                  </section>
                )
              )
            })}
          </>
        )}
        {analysis !== null && (
          <Analysis
            projectId={null}
            initialRoot={analysis || undefined}
            close={() => {
              setAnalysis(null)
              setProjects(readProjects())
            }}
          />
        )}
      </section>
    </main>
  )
}

function Workspace({
  snapshot: s,
  branch,
  reload,
  close,
  notify,
  busy,
}: {
  snapshot: Snapshot
  branch: string
  reload: (draft: boolean) => Promise<void>
  close: () => void
  notify: (message: string) => void
  busy: boolean
}) {
  const [analyzing, setAnalyzing] = useState(false)
  const { project, services, contracts, links } = s.catalog
  const [selected, setSelected] = useState<Selection | null>(null)
  const [compact, setCompact] = useState(false)
  const [owner, setOwner] = useState("")
  const [kind, setKind] = useState("")
  const [query, setQuery] = useState("")
  const [hits, setHits] = useState<Hit[]>([])
  const [decision, setDecision] = useState("")
  const input = useRef<HTMLInputElement>(null)
  useEffect(() => {
    function key(e: KeyboardEvent) {
      if (
        (e.metaKey || e.ctrlKey) &&
        e.key.toLowerCase() === "k" &&
        !document.querySelector("dialog[open]")
      ) {
        e.preventDefault()
        input.current?.focus()
        input.current?.select()
      }
    }
    window.addEventListener("keydown", key)
    return () => window.removeEventListener("keydown", key)
  }, [])
  useEffect(() => {
    let current = true
    setHits([])
    if (query.trim())
      invoke<Hit[]>("search", { query })
        .then((result) => {
          if (current) setHits(result)
        })
        .catch((e) => {
          if (current) notify(String(e))
        })
    return () => {
      current = false
    }
  }, [query, notify])
  function select(value: Selection | null, decisionId = "") {
    setQuery("")
    setDecision(decisionId)
    setSelected(value)
  }
  function showHit(hit: Hit) {
    setOwner("")
    setKind("")
    if (hit.kind === "decision") select(null, hit.id)
    else select({ type: hit.kind, id: hit.id })
  }
  const visible = services.filter(
    (v) =>
      (!owner || owner === v.owner) &&
      (!kind ||
        contracts.some(
          (c) =>
            c.kind === kind &&
            (c.provider === v.id || links.some((l) => l.contract === c.id && l.consumer === v.id)),
        )),
  )
  const filtered = contracts.filter(
    (c) =>
      (!kind || kind === c.kind) &&
      (!owner ||
        visible.some(
          (v) => c.provider === v.id || links.some((l) => l.consumer === v.id && l.contract === c.id),
        )),
  )
  return (
    <>
      <header>
        <Brand />
        <button disabled={busy} className="switch" title="Сменить проект" onClick={close}>
          {project.name}
          <ChevronDown size={15} />
        </button>
        <div
          className="lookup"
          onBlur={(e) => {
            if (!e.currentTarget.contains(e.relatedTarget)) setQuery("")
          }}
        >
          <Search size={23} />
          <input
            ref={input}
            aria-label="Поиск"
            placeholder="Что найти в проекте?"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") setQuery("")
              if (e.key === "Enter" && hits[0]) showHit(hits[0])
            }}
          />
          {query ? (
            <button
              aria-label="Очистить"
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => setQuery("")}
            >
              <X size={15} />
            </button>
          ) : (
            <kbd>⌘ K</kbd>
          )}
          {query.trim() && (
            <div className="results" onMouseDown={(e) => e.preventDefault()}>
              {hits.map((h) => (
                <button key={h.id} onClick={() => showHit(h)}>
                  {h.name}
                  <small>{{ service: "Сервис", contract: "Контракт", decision: "Решение" }[h.kind]}</small>
                </button>
              ))}
              {!hits.length && <p>Совпадений нет</p>}
            </div>
          )}
        </div>
        <div className="revision" title={s.version + " · " + s.date}>
          <GitBranch size={16} />{" "}
          <div>
            {branch} · {s.version.slice(0, 8)}
            <small>{s.date.slice(0, 10)} · локально</small>
          </div>
        </div>
        <button
          disabled={busy}
          className="border row"
          title="Перечитать каталог"
          onClick={() => reload(s.draft)}
        >
          <RefreshCw size={15} />
          <span>Перечитать каталог</span>
        </button>
        <button
          className="row border"
          disabled={busy}
          title="Анализ проектов и промпт"
          aria-label="Анализ проектов и промпт"
          onClick={() => setAnalyzing(true)}
        >
          <FolderSearch size={16} />
          <span>Анализ</span>
        </button>
      </header>
      {analyzing && <Analysis projectId={project.id} close={() => setAnalyzing(false)} />}
      <div className={compact ? "layout compact" : "layout"}>
        <nav aria-label="Каталог проекта">
          <div className="library">
            <Library size={23} />
            <h2>Каталог</h2>
            <button
              type="button"
              aria-expanded={!compact}
              title={compact ? "Развернуть каталог" : "Свернуть каталог"}
              onClick={() => setCompact(!compact)}
            >
              {compact ? <ChevronsRight size={20} /> : <ChevronsLeft size={20} />}
            </button>
          </div>
          <div className="nav-scroll">
            <label className="owner">
              <Users size={16} />
              <select
                aria-label="Ответственный"
                value={owner}
                onChange={(e) => {
                  select(null)
                  setOwner(e.target.value)
                }}
              >
                <option value="">Все команды</option>
                {[...new Set(services.map((v) => v.owner))].map((o) => (
                  <option key={o}>{o}</option>
                ))}
              </select>
              <ChevronDown size={15} />
            </label>
            <div className="segments">
              {[
                ["", "Все"],
                ["http", "HTTP"],
                ...(contracts.some((c) => c.kind === "grpc") ? [["grpc", "gRPC"]] : []),
                ...(contracts.some((c) => c.kind === "external") ? [["external", "Внешние"]] : []),
                ["event", "События"],
              ].map(([value, label]) => (
                <button
                  key={value}
                  aria-pressed={kind === value}
                  onClick={() => {
                    select(null)
                    setKind(value)
                  }}
                >
                  {label}
                </button>
              ))}
            </div>
            <h3>
              Сервисы <small>{visible.length}</small>
            </h3>
            {visible.map((v) => (
              <button
                className="item"
                aria-pressed={selected?.id === v.id}
                key={v.id}
                title={v.name}
                aria-label={v.name}
                onClick={() => select({ type: "service", id: v.id })}
              >
                <Cover id={v.id} />
                <span>
                  {v.name}
                  <small>{v.owner}</small>
                </span>
              </button>
            ))}
            <h3>
              Контракты <small>{filtered.length}</small>
            </h3>
            {filtered.map((c) => (
              <button
                key={c.id}
                title={c.name}
                aria-label={c.name}
                className="item"
                aria-pressed={selected?.id === c.id}
                onClick={() => select({ type: "contract", id: c.id })}
              >
                <span className={"protocol " + c.kind}>
                  {c.kind === "event" ? <Radio size={19} /> : <Globe size={19} />}
                </span>
                <span>{c.name}</span>
              </button>
            ))}
            <hr />
            <button
              className="item"
              title="Все решения"
              aria-label="Все решения"
              aria-pressed={!!decision}
              onClick={() => select(null, "*")}
            >
              <FileText size={16} />
              <span>Все решения</span>
            </button>
          </div>
          <div className="segments mode">
            {[false, true].map((d) => (
              <button key={String(d)} disabled={busy} aria-pressed={d === s.draft} onClick={() => reload(d)}>
                {d ? "Черновик" : "Общий снимок"}
              </button>
            ))}
          </div>
        </nav>
        <ServiceMap
          compact={compact}
          catalog={s.catalog}
          selected={selected}
          select={(value) => select(value)}
          owner={owner}
          kind={kind}
        />
        <aside>
          {selected || decision ? (
            <Details
              key={JSON.stringify([selected, decision])}
              snapshot={s}
              selected={selected}
              decision={decision}
              select={(value, id) => {
                setKind("")
                setOwner("")
                select(value, id)
              }}
              notify={notify}
              reload={reload}
              writable
            />
          ) : (
            <div className="intro">
              <h3>О проекте</h3>
              <div aria-hidden="true" className="banner folder">
                <Waypoints size={64} />
              </div>
              <h2>{project.name}</h2>
              <p>Выберите сервис для просмотра контрактов или связь для оценки влияния.</p>
              <dl>
                {[
                  ["Сервисы", services.length],
                  ["Связи", links.length],
                  ["Контракты", contracts.length],
                  ["Решения", s.catalog.decisions.length],
                  ["Формат каталога", project.format],
                ].map(([k, v]) => (
                  <div key={k}>
                    <dt>{k}</dt>
                    <dd>{v}</dd>
                  </div>
                ))}
              </dl>
            </div>
          )}
        </aside>
      </div>
    </>
  )
}

function App() {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null)
  const [branch, setBranch] = useState("")
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState("")
  const [revision, setRevision] = useState(0)
  async function load(args: { root: string; branch: string } | { draft: boolean }) {
    setBusy(true)
    setError("")
    try {
      const s = await invoke<Snapshot>("root" in args ? "connect" : "reload", args)
      if ("root" in args) {
        setBranch(args.branch)
        rememberCatalog(args.root, args.branch, s.catalog.project.name)
      }
      setSnapshot(s)
      setRevision((r) => r + 1)
    } catch (e) {
      setError(String(e))
    } finally {
      setBusy(false)
    }
  }
  if (!snapshot)
    return (
      <Welcome
        connect={(root, branch) => load({ root, branch })}
        notify={setError}
        busy={busy}
        error={error}
      />
    )
  return (
    <main className="app">
      <Workspace
        key={revision}
        snapshot={snapshot}
        branch={branch}
        reload={(draft) => load({ draft })}
        close={() => {
          setSnapshot(null)
          setError("")
        }}
        notify={setError}
        busy={busy}
      />
      <footer className={snapshot.draft || snapshot.warnings.length > 1 ? "attention" : ""}>
        <Info size={15} /> {snapshot.warnings.join(" ")}
      </footer>
      {error && (
        <div className="toast" role="alert">
          {error}
          <button aria-label="Закрыть" onClick={() => setError("")}>
            <X size={16} />
          </button>
        </div>
      )}
    </main>
  )
}

createRoot(document.getElementById("root")!).render(<App />)
