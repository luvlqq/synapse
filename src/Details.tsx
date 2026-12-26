import { useEffect, useRef, useState, type FormEvent } from "react"
import { invoke } from "@tauri-apps/api/core"
import { openUrl } from "@tauri-apps/plugin-opener"
import { writeText } from "@tauri-apps/plugin-clipboard-manager"
import { ArrowUpRight, CheckCircle2, Radio, Globe, FileText, Copy, ExternalLink, Plus, X } from "lucide-react"
import { Cover } from "./Cover"
import {
  protocolName,
  type Snapshot,
  type Selection,
  type Affected,
  type Decision,
  type Impact,
} from "./types"

type Props = {
  snapshot: Snapshot
  selected: Selection | null
  decision: string
  writable: boolean
  select: (selection: Selection | null, decision?: string) => void
  notify: (message: string) => void
  reload: (draft: boolean) => Promise<void>
}

const tabs = ["Обзор", "Влияние", "Решения", "Что проверить"]

export function Details({ snapshot, selected, decision, select, notify, writable, reload }: Props) {
  const [tab, setTab] = useState(decision ? 2 : 0)
  const [impact, setImpact] = useState<Impact>()
  const [copied, setCopied] = useState(false)
  const [editing, setEditing] = useState(false)
  const { services, contracts, links, decisions } = snapshot.catalog
  const service = services.find((v) => v.id === selected?.id)
  const contract = contracts.find((c) => c.id === selected?.id)
  const name = (id: string) =>
    services.find((v) => v.id === id)?.name ?? contracts.find((c) => c.id === id)?.name ?? id
  const related = contracts.filter(
    (c) => c.provider === service?.id || links.some((l) => l.contract === c.id && l.consumer === service?.id),
  )
  const uses = links.filter(
    (l) => l.contract === contract?.id && (!selected?.consumer || l.consumer === selected.consumer),
  )
  const objects = [
    selected?.id,
    selected?.consumer,
    ...related.map((c) => c.id),
    contract?.provider,
    ...uses.map((l) => l.consumer),
  ]
  const history = decisions.filter((d) =>
    decision ? decision === "*" || decision === d.id : d.objects.some((o) => objects.includes(o)),
  )
  useEffect(() => {
    if (contract)
      invoke<Impact>("impact", { id: contract.id })
        .then(setImpact)
        .catch((e) => notify(String(e)))
  }, [contract, notify])
  async function copy() {
    try {
      await writeText(await invoke<string>("report", { id: contract!.id }))
      setCopied(true)
      setTimeout(() => setCopied(false), 2400)
    } catch (e) {
      notify(String(e))
    }
  }
  function source(url: string, label: string) {
    return (
      <a
        href={url}
        title={url}
        onClick={(e) => {
          e.preventDefault()
          openUrl(url).catch((e) => notify(String(e)))
        }}
      >
        {label} <ExternalLink size={13} />
      </a>
    )
  }
  function object(id: string) {
    return (
      <button
        className="text"
        key={id}
        onClick={() => select({ type: services.some((v) => v.id === id) ? "service" : "contract", id })}
      >
        {name(id)} <ArrowUpRight size={13} />
      </button>
    )
  }
  function affected(consumer: Affected) {
    return (
      <article key={consumer.service.id}>
        <div className="row">
          <Cover id={consumer.service.id} />
          <div>
            <strong>{object(consumer.service.id)}</strong>
            <small>{consumer.service.owner}</small>
          </div>
        </div>
        {consumer.routes.length > 1 && <small>Несколько путей</small>}
        {consumer.routes.map((a) => (
          <div key={a.link.contract}>
            <p>{a.path.map(name).join(" → ")}</p>
            <p>{a.reason}</p>
            {source(a.link.source, "Место использования")}
            {tab === 3 &&
              a.checks.map((q, i) => (
                <div className="test" key={i}>
                  <b>Условие</b> {q.given}
                  <br />
                  <b>Действие</b> {q.action}
                  <br />
                  <b>Ожидается</b> {q.expected}
                  {q.test && <div>{source(q.test, "Автотест")}</div>}
                </div>
              ))}
            {a.gaps.map((g) => (
              <p className="gap" key={g}>
                {g}
              </p>
            ))}
          </div>
        ))}
      </article>
    )
  }
  const decisionList = (
    <>
      {writable ? (
        <button className="row border" onClick={() => setEditing(true)}>
          <Plus size={16} />
          Добавить решение
        </button>
      ) : (
        <p>Для добавления решения откройте локальный клон.</p>
      )}
      {!history.length && <p>Решения не описаны.</p>}
      {history.map((d) => (
        <article key={d.id}>
          <small>
            {d.date} · {d.author}
          </small>
          <h3>{d.title}</h3>
          <small>
            {snapshot.draft ? "Черновик · " : ""}
            {d.status} · {d.id}
          </small>
          <p>
            <b>Причина</b>
            <br />
            {d.reason}
          </p>
          <p>
            <b>Решение</b>
            <br />
            {d.decision}
          </p>
          <div className="objects">{d.objects.map(object)}</div>
          {source(d.source, "PR или задача")}
          {d.replacement && (
            <p>
              <button className="text" onClick={() => select(null, d.replacement!)}>
                Заменено на {d.replacement} ↗
              </button>
            </p>
          )}
        </article>
      ))}
    </>
  )
  return (
    <>
      <div className="heading">
        {service ? (
          <Cover id={service.id} />
        ) : (
          <span className={"protocol " + contract?.kind}>
            {contract ? contract.kind === "event" ? <Radio /> : <Globe /> : <FileText />}
          </span>
        )}
        <div>
          <small>{service ? "Сервис" : contract ? protocolName[contract.kind] : "Каталог"}</small>
          <h2>{service?.name || contract?.name || "Решения"}</h2>
        </div>
        <button aria-label="Закрыть карточку" onClick={() => select(null)}>
          <X size={18} />
        </button>
      </div>
      {!decision && (
        <div className="tabs">
          {tabs.map((t, i) => (
            <button key={t} aria-pressed={tab === i} onClick={() => setTab(i)}>
              {t}
            </button>
          ))}
        </div>
      )}
      <div className="panel" key={tab}>
        {tab === 0 && service && (
          <>
            <p>{service.purpose}</p>
            <small>Ответственный</small>
            <strong>{service.owner}</strong>
            <p>{source(service.repo, "Репозиторий")}</p>
            <small>ID · {service.id}</small>
            <h3>Контракты</h3>
            {related.length ? (
              related.map((c) => (
                <article key={c.id}>
                  <small>
                    {c.provider === service.id ? "Поставщик" : "Потребитель"} · {protocolName[c.kind]}
                  </small>
                  {object(c.id)}
                </article>
              ))
            ) : (
              <p>Контракты не описаны.</p>
            )}
            {[true, false].map((incoming) => {
              const edges = links.filter((l) =>
                related.some(
                  (c) =>
                    c.id === l.contract &&
                    (l.consumer === service.id || c.provider === service.id) &&
                    (c.kind === "event"
                      ? incoming
                        ? l.consumer
                        : c.provider
                      : incoming
                        ? c.provider
                        : l.consumer) === service.id,
                ),
              )
              return (
                <div key={String(incoming)}>
                  <h3>{incoming ? "Входящие" : "Исходящие"} связи</h3>
                  {!edges.length && <p>Нет записей.</p>}
                  {edges.map((l) => {
                    const c = related.find((c) => c.id === l.contract)!
                    const [from, to] =
                      c.kind === "event" ? [c.provider, l.consumer] : [l.consumer, c.provider]
                    return (
                      <article key={c.id + "/" + l.consumer}>
                        <small>
                          {name(from)} → {name(to)}
                        </small>
                        <button
                          className="text"
                          onClick={() => select({ type: "contract", id: c.id, consumer: l.consumer })}
                        >
                          {c.name} ↗
                        </button>
                      </article>
                    )
                  })}
                </div>
              )
            })}
          </>
        )}
        {tab === 0 && contract && (
          <>
            <small>Поставщик</small>
            {object(contract.provider)}
            <p>{source(contract.source, "Определение контракта")}</p>
            <small>ID · {contract.id}</small>
            <p>{contract.schema ? "Версия схемы · " + contract.schema : "Версия схемы не указана"}</p>
            <h3>{contract.kind === "event" ? "Подписчики" : "Клиенты"}</h3>
            {!uses.length && <p className="gap">В каталоге нет данных о потребителях</p>}
            {uses.map((l) => (
              <article key={l.consumer}>
                {object(l.consumer)}
                <small>{services.find((s) => s.id === l.consumer)?.owner}</small>
                <p>{source(l.source, "Место использования")}</p>
                <small>Проверено {l.verified}</small>
              </article>
            ))}
            {selected?.consumer && (
              <button className="text" onClick={() => select({ type: "contract", id: contract.id })}>
                Все потребители
              </button>
            )}
            <h3>Решения</h3>
            {history.length ? (
              history.map((d) => (
                <p key={d.id}>
                  <button className="text" onClick={() => select(null, d.id)}>
                    {d.title} ↗
                  </button>
                  <small>{d.status}</small>
                </p>
              ))
            ) : (
              <p>Решения не описаны.</p>
            )}
          </>
        )}
        {tab === 2 && decisionList}
        {(tab === 1 || tab === 3) &&
          (service ? (
            <>
              <p>Выберите контракт для анализа.</p>
              {related.map((c) => (
                <p key={c.id}>{object(c.id)}</p>
              ))}
              {!related.length && <p>Контракты не описаны.</p>}
            </>
          ) : (
            impact && (
              <>
                {tab === 3 && (
                  <>
                    <button className="primary" onClick={copy}>
                      {copied ? <CheckCircle2 size={16} /> : <Copy size={16} />}
                      {copied ? "Скопировано" : "Скопировать в Markdown"}
                    </button>
                    {snapshot.draft && (
                      <p>В отчёт войдут только данные общего снимка {snapshot.version.slice(0, 8)}.</p>
                    )}
                  </>
                )}
                {impact.gaps.map((g) => (
                  <p className="gap" key={g}>
                    {g}
                  </p>
                ))}
                <h3>Прямые потребители · {impact.direct.length}</h3>
                {impact.direct.map(affected)}
                <h3>Возможное косвенное влияние</h3>
                {impact.indirect.length ? (
                  impact.indirect.map(affected)
                ) : (
                  <p>В каталоге нет дополнительных связей на следующем шаге.</p>
                )}
              </>
            )
          ))}
      </div>
      {editing && (
        <Editor
          snapshot={snapshot}
          selected={selected}
          close={() => setEditing(false)}
          saved={() => {
            setEditing(false)
            reload(true)
          }}
        />
      )}
    </>
  )
}

function Editor({
  snapshot,
  selected,
  close,
  saved,
}: {
  snapshot: Snapshot
  selected: Selection | null
  close: () => void
  saved: () => void
}) {
  const dialog = useRef<HTMLDialogElement>(null)
  const [preview, setPreview] = useState("")
  const [error, setError] = useState("")
  const [busy, setBusy] = useState(false)
  const [draft, setDraft] = useState<Decision>()
  useEffect(() => {
    dialog.current?.showModal()
  }, [])
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const form = new FormData(event.currentTarget)
    setBusy(true)
    setError("")
    try {
      if (preview) {
        await invoke("save", { decision: draft })
        saved()
      } else {
        const decision = {
          ...Object.fromEntries(form),
          objects: form.getAll("objects"),
          replacement: null,
        } as Decision
        setDraft(decision)
        setPreview(await invoke<string>("preview", { decision }))
      }
    } catch (e) {
      setError(String(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <dialog ref={dialog} onCancel={close} aria-label="Новое решение">
      <form onSubmit={submit}>
        <div className="heading">
          <h2>{preview ? "Проверить Markdown" : "Новое решение"}</h2>
          <button aria-label="Закрыть" type="button" onClick={close}>
            <X size={18} />
          </button>
        </div>
        <div hidden={!!preview}>
          <label>
            ID файла
            <input name="id" required placeholder="cancel-v2" maxLength={128} />
          </label>
          <label>
            Заголовок
            <input name="title" required />
          </label>
          <fieldset>
            <legend>Затронутые объекты</legend>
            {[...snapshot.catalog.services, ...snapshot.catalog.contracts].map((o) => (
              <label key={o.id}>
                <input
                  type="checkbox"
                  name="objects"
                  value={o.id}
                  defaultChecked={selected?.id === o.id || selected?.consumer === o.id}
                />
                {o.name}
              </label>
            ))}
          </fieldset>
          <label>
            Причина
            <textarea name="reason" required />
          </label>
          <label>
            Решение
            <textarea name="decision" required />
          </label>
          <div className="row">
            <label>
              Автор
              <input name="author" required />
            </label>
            <label>
              Дата
              <input type="date" name="date" defaultValue={new Date().toLocaleDateString("sv-SE")} required />
            </label>
            <label>
              Статус
              <select name="status">
                <option>предложено</option>
                <option>принято</option>
              </select>
            </label>
          </div>
          <label>
            Ссылка на PR или задачу
            <input type="url" name="source" placeholder="https://" required />
          </label>
        </div>
        {preview && <pre>{preview}</pre>}
        <p>Файл сохранится в рабочей копии. Опубликуйте его через Git после ревью.</p>
        {error && <p role="alert">{error}</p>}
        <div className="row">
          {preview && (
            <button
              type="button"
              className="border"
              onClick={() => {
                setPreview("")
                setError("")
              }}
            >
              Изменить
            </button>
          )}
          <button className="primary" disabled={busy}>
            {preview ? "Сохранить Markdown" : "Проверить содержимое"}
          </button>
        </div>
      </form>
    </dialog>
  )
}
