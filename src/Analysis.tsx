import { useEffect, useRef, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { writeText } from "@tauri-apps/plugin-clipboard-manager"
import { Copy, FolderSearch, X } from "lucide-react"
import { ServiceMap } from "./Map"
import { groupId, previewGraph, promptFor, scoped, gaps, integration, type Scan } from "./discovery"
import { protocolName, type Selection } from "./types"
import { rememberAnalysis } from "./history"
import "./analysis.css"

type Props = { initialRoot?: string; projectId: string | null; close: () => void }

export function Analysis({ initialRoot, projectId, close }: Props) {
  const ref = useRef<HTMLDialogElement>(null)
  const [root, setRoot] = useState(initialRoot)
  const [chosen, setChosen] = useState(new Set<string>())
  const [scan, setScan] = useState<Scan>()
  const [error, setError] = useState("")
  const [busy, setBusy] = useState(false)
  useEffect(() => {
    ref.current?.showModal()
    if (initialRoot) void choose(initialRoot)
    return () => {
      void invoke("forget_sources")
    }
  }, [])
  async function choose(path: string | null = null) {
    setBusy(true)
    setError("")
    try {
      const next = await invoke<[string, Scan] | null>("analyze", { root: path })
      if (next) {
        setChosen(
          new Set(
            next[1].repos.map((r) => r.name).filter((name) => !scan || root !== next[0] || chosen.has(name)),
          ),
        )
        setRoot(next[0])
        setScan(next[1])
        rememberAnalysis(next[0])
      }
    } catch (e) {
      setScan(undefined)
      setError(String(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <dialog
      className="analysis"
      ref={ref}
      aria-label="Анализ проектов"
      onCancel={(e) => {
        if (busy) e.preventDefault()
        else close()
      }}
    >
      <div className="row">
        <FolderSearch size={25} />
        <h2>Анализ проектов {scan && root && <small title={root}>{root.split("/").pop()}</small>}</h2>
        {scan && root && !busy && (
          <button className="text" onClick={() => choose(root)}>
            Пересканировать
          </button>
        )}
        {scan && !busy && (
          <button className="border" disabled={busy} onClick={() => choose()}>
            Другая папка
          </button>
        )}
        <button disabled={busy} onClick={close} aria-label="Закрыть анализ">
          <X />
        </button>
      </div>
      {error && <p role="alert">{error}</p>}
      {busy ? (
        <p role="status">Читаю локальные коммиты…</p>
      ) : scan ? (
        <Review scan={scan} projectId={projectId} chosen={chosen} setChosen={setChosen} />
      ) : (
        <section className="scan-start">
          <h2>Найдём зависимости по коду</h2>
          <p>
            Выберите общую папку локальных Git-репозиториев. Synapse прочитает сохранённые в Git версии Go,
            Protobuf, JavaScript и TypeScript и покажет возможные связи HTTP, gRPC и Kafka, а также внешние
            API, базы данных и RPC.
          </p>
          <button className="primary" disabled={busy} onClick={() => choose()}>
            <FolderSearch size={18} />
            Выбрать папку проектов
          </button>
          <small>
            Без отправки данных и запуска агентов. Предпросмотр не меняет каталог, MCP или инструкции.
          </small>
        </section>
      )}
    </dialog>
  )
}

function Review({
  scan,
  projectId,
  chosen,
  setChosen,
}: {
  scan: Scan
  projectId: string | null
  chosen: Set<string>
  setChosen: (value: Set<string>) => void
}) {
  const [tab, setTab] = useState(0)
  const [status, setStatus] = useState("")
  const current = scoped(scan, chosen)
  const { repos, edges, external } = current
  const prompt = tab === 1 ? promptFor(repos, edges, projectId, current) : ""
  function toggle(name: string) {
    const next = new Set(chosen)
    if (next.has(name)) next.delete(name)
    else next.add(name)
    setChosen(next)
    setStatus("")
  }
  return (
    <>
      <div className="tabs">
        {["Связи", "Промпт", "Правила"].map((t, i) => (
          <button key={t} aria-pressed={i === tab} onClick={() => setTab(i)}>
            {t}
          </button>
        ))}
        <small>
          Репозитории · {repos.length}/{scan.repos.length}　 Внутренние связи · {edges.length}　 Внешние связи ·{" "}
          {external.length}
        </small>
      </div>
      <div className="scan-body">
        <section className="scan-list">
          <strong>На карте и в промпте</strong>
          {scan.repos.map((r) => (
            <label key={r.name}>
              <input type="checkbox" checked={chosen.has(r.name)} onChange={() => toggle(r.name)} />
              <span>
                {r.name}
                <small>
                  {r.branch} · {r.revision.slice(0, 8)} · файлов {r.files}
                </small>
              </span>
            </label>
          ))}
        </section>
        {!repos.length ? (
          <p>Выберите хотя бы один репозиторий.</p>
        ) : tab === 0 ? (
          <Findings key={JSON.stringify([...chosen])} scan={current} />
        ) : tab === 1 ? (
          <section className="scan-action">
            <h2>Промпт для Codex или Claude</h2>
            <p>
              {projectId ? "Обновление каталога " + projectId : "Подготовка нового каталога"}. Проверьте
              перечень репозиториев и передавайте данные только разрешённым для проекта инструментам.
            </p>
            <pre tabIndex={0}>{prompt}</pre>
            <button
              className="primary"
              onClick={() =>
                writeText(prompt).then(
                  () => setStatus("Промпт скопирован"),
                  (e) => setStatus(String(e)),
                )
              }
            >
              <Copy size={17} />
              {status || "Скопировать промпт"}
            </button>
          </section>
        ) : (
          <Rules key={JSON.stringify([...chosen])} names={repos.map((r) => r.name)} />
        )}
      </div>
      <small className="scan-note">
        Предварительная карта · Стрелки указывают направление вызова. Внешние системы сгруппированы по
        названию. Общие экземпляры и динамические топики требуют проверки. {scan.warnings.join(" ")}
      </small>
    </>
  )
}

function Findings({ scan }: { scan: Scan }) {
  const [selection, select] = useState<Selection | null>(null)
  const [filter, setFilter] = useState("all")
  const [query, setQuery] = useState("")
  const { repos, edges, external, declarations, unresolved } = scan
  const orphan = gaps(scan)
  const protocols = ["grpc", "http", "event"] as const
  const filters = [
    ["all", "Все"],
    ...protocols
      .filter((k) => declarations.some((d) => d.kind === k) || unresolved.some((u) => u.kind === k))
      .map((k) => [k, protocolName[k] + " · " + declarations.filter((d) => d.kind === k).length]),
    ["external", "Внешние системы · " + new Set(external.map((e) => e.name)).size],
    ["missing", "Пробелы · " + (orphan.length + unresolved.length)],
  ]
  function match(kind: string, ...text: (string | undefined | null)[]) {
    return (
      (filter === "all" || filter === kind || filter === "missing") &&
      text.join(" ").toLowerCase().includes(query.trim().toLowerCase())
    )
  }
  const matched =
    filter === "missing"
      ? []
      : edges.filter((e) =>
          match(e.kind, e.provider, e.consumer, e.name, e.service, e.definition, e.usage, ...(e.also ?? [])),
        )
  const deps =
    filter === "missing"
      ? []
      : external.filter((e) => match("external", e.name, e.consumer, e.usage, e.evidence))
  const defs = orphan.filter((d) => match(d.kind, d.name, d.service, d.provider, d.definition))
  const calls = unresolved.filter((c) => match(c.kind, c.name, c.consumer, c.usage))
  const connected = new Set([
    ...matched.flatMap((e) => [e.provider, e.consumer]),
    ...deps.map((d) => d.consumer),
    ...defs.map((d) => d.provider),
    ...calls.map((c) => c.consumer),
  ])
  const graph = previewGraph(
    repos.filter((r) => (filter === "all" && !query) || connected.has(r.name)),
    matched,
    { ...scan, external: deps },
  )
  const sites = [...matched, ...deps.map(integration)].filter(
    (e) =>
      !selection ||
      (selection.type === "service"
        ? [e.provider, e.consumer].includes(selection.id)
        : groupId(e) === selection.id),
  )
  const missing = [
    ...defs.map((d) => ({
      kind: d.kind,
      name: d.name,
      service: d.service,
      repo: d.provider,
      source: d.definition,
      reason: d.excluded
        ? "Клиент за пределами выборки"
        : d.registered
          ? "Клиент не найден"
          : "Регистрация сервера не найдена",
    })),
    ...calls.map((c) => ({
      kind: c.kind,
      name: c.name,
      service: c.service,
      repo: c.consumer,
      source: c.usage,
      reason: c.reason,
    })),
  ].filter((d) => !selection || (selection.type === "service" && d.repo === selection.id))
  return (
    <>
      <section className="scan-map">
        <div className="scan-layers" aria-label="Слои карты">
          {filters.map(([id, label]) => (
            <button
              key={id}
              aria-pressed={filter === id}
              onClick={() => {
                setFilter(id)
                select(null)
              }}
            >
              {label}
            </button>
          ))}
        </div>
        <ServiceMap
          key={JSON.stringify([filter, query])}
          catalog={graph}
          owner=""
          kind=""
          compact={false}
          selected={selection}
          select={select}
        />
      </section>
      <section className="scan-list findings">
        <input
          type="search"
          aria-label="Поиск по зависимостям"
          placeholder="Метод, сервис или файл"
          value={query}
          onChange={(e) => {
            setQuery(e.currentTarget.value)
            select(null)
          }}
        />
        <div key={JSON.stringify([filter, query, selection])}>
          <strong>
            Связи · {sites.length}　Пробелы · {missing.length}
          </strong>
          {selection && (
            <button className="text" onClick={() => select(null)}>
              Снять выделение
            </button>
          )}
          {!sites.length && !missing.length && (
            <p>Совпадений нет. Зависимости могут задаваться динамически.</p>
          )}
          {missing.map((d, i) => (
            <article key={i}>
              <small>
                {protocolName[d.kind]} · {d.repo}
              </small>
              <button className="text" onClick={() => select({ type: "service", id: d.repo })}>
                {d.name}
              </button>
              <small>{d.service}</small>
              {d.source}
              <small className="not-found">{d.reason}</small>
            </article>
          ))}
          {sites.map((e, i) => (
            <article key={i}>
              <small>
                {e.category ?? protocolName[e.kind]}
                {e.service && " · " + e.service}
              </small>
              <button
                className="text"
                onClick={() => select({ type: "contract", id: groupId(e), consumer: e.consumer })}
              >
                {e.name}
              </button>
              <small>{e.category ? "Признак в коде" : "Поставщик · " + e.provider}</small>
              {e.definition}
              <small>Потребитель · {e.consumer}</small>
              {[e.usage, ...(e.also ?? [])].join(", ")}
            </article>
          ))}
        </div>
      </section>
    </>
  )
}

function Rules({ names }: { names: string[] }) {
  const [repo, setRepo] = useState(names[0])
  const [file, setFile] = useState("AGENTS.md")
  const [block, setBlock] = useState("")
  const [message, setMessage] = useState("")
  const [busy, setBusy] = useState(false)
  useEffect(() => {
    let active = true
    setBlock("")
    setMessage("")
    invoke<string>("preview_rule", { repo, file }).then(
      (text) => {
        if (active) setBlock(text)
      },
      (e) => {
        if (active) setMessage(String(e))
      },
    )
    return () => {
      active = false
    }
  }, [repo, file])
  async function apply() {
    setBusy(true)
    try {
      if (await invoke<boolean>("apply_rule", { repo, file, expected: block })) {
        setBlock("")
        setMessage("Правило добавлено в " + repo + "/" + file)
      }
    } catch (e) {
      setMessage(String(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <section className="scan-action">
      <h2>Актуализация схем</h2>
      <p>
        Правило появится в конце выбранного файла. Если файла нет, Synapse создаст его после подтверждения.
      </p>
      <div className="row">
        <label>
          Репозиторий
          <select disabled={busy} value={repo} onChange={(e) => setRepo(e.target.value)}>
            {names.map((n) => (
              <option key={n}>{n}</option>
            ))}
          </select>
        </label>
        <label>
          Инструкции
          <select disabled={busy} value={file} onChange={(e) => setFile(e.target.value)}>
            <option>AGENTS.md</option>
            <option>CLAUDE.md</option>
          </select>
        </label>
      </div>
      {message && <p role="status">{message}</p>}
      {block && (
        <>
          <pre>{block.trim()}</pre>
          <button className="primary" disabled={busy} onClick={apply}>
            Добавить правило в {file}
          </button>
        </>
      )}
    </section>
  )
}
