const statuses = { open: 'Открыта', doing: 'В работе', review: 'На проверке', done: 'Выполнена' }
const stages = { open: 'Ожидает', doing: 'В работе', done: 'Перешёл' }
const priorities = { high: 'Высокий', medium: 'Средний', low: 'Низкий' }

export function filterItems(items, kind, { team, status, assignee, query = '' }) {
  const term = query.trim().toLowerCase()
  return items.filter(i => i.kind === kind && (!team || i.team === team) &&
    (status === 'active' ? i.status !== 'done' : !status || i.status === status) &&
    (!assignee || i.assignee === assignee) &&
    (!term || ['#' + i.id, i.title, i.description, i.service, i.contract, i.consumer, i.decision, i.team, i.assignee]
      .some(value => value?.toLowerCase().includes(term))))
}

export function consumerCount(catalog, item) {
  const ids = new Set(catalog.contracts.filter(c =>
    item.contract ? c.id === item.contract : c.provider === item.service).map(c => c.id))
  const affected = catalog.links.filter(l => ids.has(l.contract) && (!item.consumer || l.consumer === item.consumer))
  return new Set(affected.map(l => l.consumer)).size
}

export function itemPayload(kind, values) {
  const item = Object.fromEntries(Object.entries(values).map(([k, v]) => [k, v.trim()]))
  return { ...item, kind, debt: Number(item.debt) || null, release: Number(item.release) || null }
}

function unique(values) {
  return [...new Set(values.filter(Boolean))].sort((a, b) => a.localeCompare(b, 'ru')).map(v => [v, v])
}

function choices(select, entries, value) {
  select.replaceChildren()
  for (const [id, label] of entries) select.add(new Option(label, id))
  // A Git refresh may retire a service or contract while its work is still open.
  if (value && !entries.some(([id]) => id === value)) select.add(new Option(value + ' (нет в каталоге)', value))
  select.value = value ?? ''
}

export function pair(el, ...children) {
  const row = el('div', '', 'pair')
  row.append(...children)
  return row
}

export function control(el, label, name, value, type, limit) {
  const field = el('label', label)
  const input = el(Array.isArray(type) ? 'select' : type === 'textarea' ? 'textarea' : 'input')
  if (Array.isArray(type)) choices(input, type, value)
  else {
    if (type !== 'textarea') input.type = type
    if (limit) input.maxLength = limit
    input.value = value ?? ''
  }
  input.name = name
  field.append(input)
  return field
}

export function editor(ctx, title) {
  const { el } = ctx
  const root = document.getElementById('portal')
  const dialog = el('dialog', '', 'work-dialog')
  dialog.setAttribute('aria-label', title)
  const header = el('header')
  const close = el('button', '×', 'close')
  close.setAttribute('aria-label', 'Закрыть')
  const form = el('form')
  form.autocomplete = 'off'
  const warning = el('p')
  warning.setAttribute('role', 'alert')
  header.append(el('h2', title), close)
  dialog.append(header, warning, form)
  root.append(dialog)
  let dirty = false
  form.addEventListener('input', () => { dirty = true })
  function canLeave() {
    const draft = dialog.querySelector('textarea[name=text]')?.value.trim()
    return !root.hasAttribute('aria-busy') && (!(dirty || draft) || confirm('Закрыть без сохранения изменений?'))
  }
  close.onclick = () => { if (canLeave()) dialog.close() }
  dialog.oncancel = e => { if (!canLeave()) e.preventDefault() }
  dialog.onclose = () => {
    dialog.remove()
    if (document.activeElement === document.body) root.querySelector('section:not([hidden]) h1')?.focus({ preventScroll: true })
  }
  // A refresh after posting a comment may already include another editor's changes.
  let revision = ctx.snapshot.revision
  async function save(change) {
    if (revision !== ctx.snapshot.revision) {
      throw new Error('Проект изменился. Скопируйте свои правки и откройте карточку заново.')
    }
    revision = (await ctx.save(change)).revision
  }
  function submit(text, action) {
    const button = el('button', text, 'primary')
    form.append(button)
    form.onsubmit = e => {
      e.preventDefault()
      const comment = dialog.querySelector('textarea[name=text]')
      if (comment?.value.trim()) {
        comment.setCustomValidity('Сначала добавьте комментарий или очистите его текст.')
        comment.reportValidity()
        comment.setCustomValidity('')
        return
      }
      const fields = Object.fromEntries(new FormData(form))
      ctx.run(button, async () => {
        await save(action(fields))
        dialog.close()
      })
    }
  }
  return { dialog, form, submit, canLeave, save }
}

function tracker(ctx, item, external) {
  const { el, snapshot } = ctx
  const panel = el('details', '', 'work-tracker')
  panel.append(el('summary', 'Создать задачу в GitHub или GitLab'))
  const repo = snapshot.catalog.services.find(s => s.id === item.service)?.repo
  const match = repo?.match(/^https:\/\/(github|gitlab)\.com\/([\w./-]+?)\/?$/i)
  const host = control(el, 'Площадка', '', match?.[1].toLowerCase() || 'github', [['github', 'GitHub'], ['gitlab', 'GitLab']])
  const path = control(el, 'Репозиторий', '', match?.[2].replace(/\.git$/, ''), 'text', 512)
  path.lastChild.placeholder = 'group/project'
  const preview = el('div', '', 'work-preview')
  panel.append(pair(el, host, path), preview)
  function show() {
    preview.replaceChildren()
    const repository = path.lastChild.value.trim()
    if (!repository) return
    try {
      const url = new URL(ctx.issueUrl(item, host.lastChild.value, repository))
      const content = [...url.searchParams.values()].join('\n')
      preview.append(el('small', 'При переходе на ' + url.hostname + ' в адресе будут переданы сохранённые данные. Проверьте их перед отправкой.'),
        el('p', content), ctx.link('Открыть черновик', url.href),
        el('small', 'После создания вставьте ссылку на задачу в карточку и сохраните её.'))
    } catch (error) {
      preview.append(el('small', error.message))
    }
  }
  panel.oninput = show
  show()
  if (snapshot.user.role === 'admin' && /^https:\/\/(?:github\.com\/[\w.-]+\/[\w.-]+\/issues|gitlab\.com\/[\w./-]+\/-\/(?:issues|work_items))\/[1-9]\d*$/.test(item.external)) {
    const check = el('button', 'Проверить статус')
    check.type = 'button'
    const result = el('small')
    result.setAttribute('role', 'status')
    check.onclick = () => ctx.run(check, async () => {
      result.textContent = ''
      if (external.value.trim() !== item.external) throw new Error('Сначала сохраните новую ссылку.')
      if (ctx.snapshot.work.items.find(i => i.id === item.id)?.external !== item.external) {
        throw new Error('Ссылка изменилась. Откройте карточку заново.')
      }
      const { state } = await ctx.issueState(item.id)
      result.textContent = state === 'closed' ? 'Внешняя задача закрыта' : 'Внешняя задача открыта'
    })
    external.parentNode.after(pair(el, check, result))
  }
  return panel
}

export function openItem(ctx, fields = {}) {
  const { snapshot, el } = ctx
  const { catalog, work, releases } = snapshot
  const canEdit = snapshot.user.role !== 'viewer'
  const item = { kind: 'task', priority: 'medium', status: 'open', ...fields }
  const { id, kind } = item
  const debt = kind === 'debt'
  const title = id ? (debt ? 'Техдолг #' : 'Задача #') + id : (debt ? 'Новая запись техдолга' : 'Новая задача')
  const { dialog, form, submit, canLeave, save } = editor(ctx, title)
  const inputs = el('div', '', 'work-fields')
  form.append(inputs)
  const field = (label, name, type, limit) => control(el, label, name, item[name], type, limit)
  const optional = entries => [['', 'Не выбрано'], ...entries]
  const services = new Map(catalog.services.map(s => [s.id, s]))
  const service = field('Сервис', 'service', optional(catalog.services.map(s => [s.id, s.name])))
  const contract = field('Контракт', 'contract', optional(catalog.contracts.map(c => [c.id, c.name + ' · ' + c.provider])))
  const consumer = field('Потребитель', 'consumer', [])
  const team = field('Команда', 'team', 'text', 128)
  const owner = () => {
    const provider = catalog.contracts.find(c => c.id === contract.lastChild.value)?.provider
    return services.get(consumer.lastChild.value || service.lastChild.value || provider)?.owner || ''
  }
  function updateConsumers(value) {
    const options = catalog.links.filter(l => l.contract === contract.lastChild.value)
      .map(l => [l.consumer, services.get(l.consumer)?.name || l.consumer])
    choices(consumer.lastChild, optional(options), value)
    consumer.lastChild.disabled = !options.length && !value
  }
  updateConsumers(item.consumer)
  let suggested = owner()
  if (!id && !item.team) team.lastChild.value = suggested
  function updateTeam() {
    const next = owner()
    if (!team.lastChild.value || team.lastChild.value === suggested) team.lastChild.value = next
    suggested = next
  }
  contract.lastChild.onchange = () => {
    updateConsumers(contract.lastChild.value === item.contract ? item.consumer : '')
    updateTeam()
  }
  service.lastChild.onchange = consumer.lastChild.onchange = updateTeam
  const name = field('Название', 'title', 'text', 240)
  name.lastChild.required = true
  const description = field(debt ? 'Проблема и последствия' : 'Описание и критерии выполнения', 'description', 'textarea', 8000)
  description.lastChild.rows = 3
  const external = field('Ссылка на внешнюю задачу', 'external', 'url', 2048)
  const decision = field('Архитектурное решение', 'decision', optional(catalog.decisions.map(d => [d.id, d.title])))
  const release = field('Релиз', 'release', optional(releases.map(r => [r.id, r.title])))
  inputs.append(name, description, pair(el, field('Статус', 'status', Object.entries(statuses)),
    field(debt ? 'Риск' : 'Приоритет', 'priority', Object.entries(priorities)),
    field(debt ? 'Дата пересмотра' : 'Срок', 'due', 'date')),
    pair(el, team, field('Исполнитель', 'assignee', 'text', 128)), pair(el, service, contract, consumer))
  const bindings = el('details')
  bindings.append(el('summary', debt ? 'Решение и релиз' : 'Решение, релиз и техдолг'), pair(el, decision, release))
  bindings.open = !!(item.decision || item.release || item.debt)
  if (!debt) bindings.append(field('Технический долг', 'debt', optional(work.items.filter(i => i.kind === 'debt').map(i => [i.id, '#' + i.id + ' ' + i.title]))))
  inputs.append(bindings, external)
  const links = el('div', '', 'links')
  if (id) {
    function jump(label, open) {
      const button = el('button', label, 'quiet')
      button.type = 'button'
      button.onclick = () => {
        if (!canLeave()) return
        dialog.close()
        open()
      }
      links.append(button)
    }
    if (services.has(item.service)) jump('К сервису', () => ctx.service(item.service))
    for (const [label, rows, key, value, page] of [
      ['К контракту', catalog.contracts, 'contract', item.contract, 'contracts'],
      ['К решению', catalog.decisions, 'decision', item.decision, 'decisions'],
      ['К релизу', releases, 'releaseId', item.release, 'releases']
    ]) {
      if (rows.some(row => row.id === value)) jump(label, () => {
        ctx.filters[key] = value
        ctx.go(page)
      })
    }
  }
  if (item.external) links.append(ctx.link('Открыть внешнюю задачу', item.external))
  if (links.childElementCount) form.append(links)
  if (canEdit) {
    if (id) dialog.append(tracker(ctx, item, external.lastChild))
    submit(id ? 'Сохранить изменения' : debt ? 'Добавить в техдолг' : 'Создать задачу',
      values => ({ action: 'save_item', id, item: itemPayload(kind, values) }))
  } else {
    const summary = el('dl')
    for (const label of inputs.querySelectorAll('label')) {
      const input = label.lastChild
      if (input.value && input !== external.lastChild) {
        summary.append(el('dt', label.firstChild.textContent), el('dd', input.selectedOptions?.[0]?.textContent || input.value))
      }
    }
    inputs.replaceWith(summary)
  }
  if (id) {
    const related = work.items.filter(i => debt ? i.debt === id : i.id === item.debt)
    function follow(record) {
      if (!canLeave()) return
      dialog.close()
      dialog.remove()
      openItem(ctx, record)
    }
    if (related.length || debt && canEdit) {
      dialog.append(el('h3', debt ? 'Связанные задачи' : 'Связанный техдолг'))
      const links = el('div', '', 'links')
      for (const other of related) {
        const button = el('button', '#' + other.id + ' ' + other.title + ' · ' + statuses[other.status])
        button.onclick = () => follow(ctx.snapshot.work.items.find(i => i.id === other.id))
        links.append(button)
      }
      if (debt && canEdit) {
        const add = el('button', 'Создать задачу')
        add.onclick = () => follow({ kind: 'task', debt: id, service: item.service, contract: item.contract,
          consumer: item.consumer, decision: item.decision, release: item.release, team: item.team, priority: item.priority })
        links.append(add)
      }
      dialog.append(links)
    }
    dialog.append(el('h3', 'Комментарии'))
    for (const comment of item.comments) {
      dialog.append(el('small', comment.actor + ' · ' + new Date(comment.at).toLocaleString('ru-RU')), el('p', comment.text, 'work-comment'))
    }
    if (canEdit) {
      const note = el('form')
      const comment = control(el, 'Новый комментарий', 'text', '', 'textarea', 2000)
      comment.lastChild.required = true
      const add = el('button', 'Добавить комментарий')
      note.append(comment, add)
      dialog.append(note)
      note.onsubmit = e => {
        e.preventDefault()
        const text = comment.lastChild.value.trim()
        ctx.run(add, async () => {
          await save({ action: 'comment', id, text })
          note.before(el('small', snapshot.user.name + ' · только что'), el('p', text, 'work-comment'))
          note.reset()
          comment.lastChild.focus()
        })
      }
    } else if (!item.comments.length) dialog.append(el('small', 'Комментариев пока нет.'))
  }
  dialog.showModal()
}

function startMigration(ctx) {
  const { el, snapshot: { catalog } } = ctx
  const { dialog, form, submit } = editor(ctx, 'Новая миграция')
  const ids = new Set(catalog.links.map(l => l.contract))
  const contracts = catalog.contracts.filter(c => ids.has(c.id)).map(c => [c.id, c.name + ' · ' + c.provider])
  if (!contracts.length) {
    form.append(el('p', 'Для миграции укажите хотя бы одного потребителя контракта в каталоге и обновите проект.'))
  } else {
    const title = control(el, 'Название', 'title', '', 'text', 240)
    const providers = new Set(catalog.contracts.filter(c=>ids.has(c.id)).map(c=>c.provider))
    const services = catalog.services.filter(s=>providers.has(s.id)).map(s=>[s.id,s.name])
    const scope = control(el,'Источник','scope','contract',[['contract','Контракт'],['service','Весь сервис']])
    const source = control(el, 'Исходный контракт', 'contract', contracts[0][0], contracts)
    const provider = control(el, 'Исходный сервис', 'service', services[0][0], services)
    const target = control(el, 'Целевая версия или сервис', 'target', '', 'text', 240)
    const consumers = el('small')
    title.lastChild.required = target.lastChild.required = true
    scope.lastChild.onchange = source.lastChild.onchange = provider.lastChild.onchange = () => {
      const byService = scope.lastChild.value === 'service'
      source.hidden = source.lastChild.disabled = byService
      provider.hidden = provider.lastChild.disabled = !byService
      const sources = new Set(byService ? catalog.contracts.filter(c=>c.provider === provider.lastChild.value).map(c=>c.id) : [source.lastChild.value])
      const names = [...new Set(catalog.links.filter(l=>sources.has(l.contract)).map(l=>l.consumer))]
      consumers.textContent = 'Потребители (' + names.length + ') — ' + names.join(', ')
    }
    source.lastChild.onchange()
    form.append(title, pair(el,scope,source,provider), consumers, target, control(el, 'Завершить до', 'due', '', 'date'))
    submit('Начать миграцию', ({scope,...values}) => ({ action: 'start_migration', ...values }))
  }
  dialog.showModal()
}

function updateProgress(ctx, migration, entry) {
  const { el } = ctx
  const { dialog, form, submit } = editor(ctx, 'Переход сервиса ' + entry.consumer)
  form.append(el('small', migration.title + ' · ' + entry.team),
    control(el, 'Исполнитель', 'assignee', entry.assignee, 'text', 128),
    control(el, 'Статус перехода', 'status', entry.status, Object.entries(stages)))
  submit('Сохранить переход', values => ({ action: 'progress', id: migration.id, consumer: entry.consumer, ...values }))
  dialog.showModal()
}

function deadline(due, done, el) {
  if (!due) return el('small', 'Без срока')
  const expired = !done && new Date(due + 'T23:59:59.999') < Date.now()
  return el('small', (expired ? 'Просрочено · ' : '') + due.split('-').reverse().join('.'), expired ? 'work-overdue' : '')
}

function migrationRows(ctx, list, filters) {
  const { el, snapshot: { work, user, catalog } } = ctx
  const canEdit = user.role !== 'viewer'
  const services = new Map(catalog.services.map(s => [s.id, s.name]))
  for (const migration of work.migrations.toReversed()) {
    const { contract, consumers, target, title, due } = migration
    const entries = consumers.filter(c => !filters.team || c.team === filters.team)
    if (!entries.length) continue
    const box = el('div', '', 'work-migration')
    const heading = el('div', '', 'work-transition')
    const caption = el('div')
    caption.append(el('h2', title), el('small', (contract || 'Сервис ' + migration.service) + ' → ' + target))
    const total = consumers.length
    const done = consumers.filter(c => c.status === 'done').length
    const summary = el('div', 'Перешли ' + done + ' из ' + total + ' · ' + Math.floor(100 * done / total) + '%')
    const progress = el('progress')
    progress.setAttribute('aria-label', 'Общий прогресс миграции ' + title)
    progress.max = total
    progress.value = done
    summary.append(progress)
    heading.append(caption, summary, deadline(due, done === total, el))
    box.append(heading)
    for (const entry of entries) {
      const row = el(canEdit ? 'button' : 'div', '', 'work-transition')
      const name = el('strong', services.get(entry.consumer) || entry.consumer)
      name.append(el('small', entry.team))
      row.append(name, el('span', entry.assignee || 'Не назначен'),
        el('span', stages[entry.status], 'work-' + entry.status))
      if (canEdit) row.onclick = () => updateProgress(ctx, migration, entry)
      box.append(row)
    }
    list.append(box)
  }
  return list.childElementCount
}

function itemRows(ctx, list, filters, kind) {
  const { el, snapshot: { work, catalog } } = ctx
  const matches = filterItems(work.items, kind, filters)
  const debt = kind === 'debt'
  if (matches.length) {
    const labels = el('div', '', 'work-row labels')
    for (const label of [debt ? 'Технический долг' : 'Задача', 'Исполнитель', debt ? 'Риск' : 'Приоритет', 'Статус']) {
      labels.append(el('span', label))
    }
    list.append(labels)
  }
  for (const item of matches.reverse()) {
    const row = el('button', '', 'work-row')
    const title = el('span', '#' + item.id + ' ' + item.title)
    const edge = [item.consumer, item.contract].filter(Boolean).join(' → ')
    const target = [item.service !== item.consumer && item.service, edge].filter(Boolean).join(' · ')
    const age = Math.max(0, Math.floor((Date.now() - Date.parse(item.created_at)) / 86400000))
    title.append(el('small', (target || 'Проект') + ' · ' + (age ? age + ' дн.' : 'меньше дня')))
    const assigned = el('span', item.assignee || 'Не назначен')
    assigned.append(el('small', item.team || 'Без команды'))
    const priority = el('span', priorities[item.priority], 'work-' + item.priority)
    if (debt && (item.contract || item.service)) priority.append(el('small', 'Потребителей — ' + consumerCount(catalog, item)))
    if (!debt && item.debt) priority.append(el('small', 'Техдолг #' + item.debt))
    const status = el('span', statuses[item.status], 'work-' + item.status)
    status.append(deadline(item.due, item.status === 'done', el))
    row.append(title, assigned, priority, status)
    row.onclick = () => openItem(ctx, item)
    list.append(row)
  }
  return matches.length
}

export function renderWork(ctx, page, container) {
  const { el, snapshot: { user, work } } = ctx
  const filters = ctx.filters[page] ??= {}
  const migrating = page === 'migrations'
  const kind = page === 'debt' ? 'debt' : 'task'
  const header = el('header')
  const title = el('h1', { tasks: 'Задачи', debt: 'Технический долг', migrations: 'Миграции' }[page])
  const count = el('span', '', 'work-count')
  count.setAttribute('role', 'status')
  title.append(count)
  header.append(title)
  if (user.role !== 'viewer') {
    const add = el('button', { tasks: 'Новая задача', debt: 'Добавить долг', migrations: 'Новая миграция' }[page], 'primary')
    add.onclick = () => migrating ? startMigration(ctx) : openItem(ctx, { kind })
    header.append(add)
  }
  const bar = el('div', '', 'filters work-filters')
  const list = el('div')
  container.replaceChildren(header, bar, list)
  const entries = migrating ? work.migrations.flatMap(m => m.consumers) : work.items.filter(i => i.kind === kind)
  function refresh() {
    list.replaceChildren()
    const size = migrating ? migrationRows(ctx, list, filters) : itemRows(ctx, list, filters, kind)
    count.textContent = size
    if (!size) {
      const empty = { tasks: 'В проекте пока нет задач.', debt: 'В проекте пока нет записей техдолга.', migrations: 'В проекте пока нет миграций.' }
      list.append(el('p', entries.length ? 'Совпадений нет. Измените фильтры.' : empty[page], 'work-empty'))
    }
  }
  function filter(name, label, options) {
    const input = el(options ? 'select' : 'input')
    input.setAttribute('aria-label', label)
    if (options) {
      if (!options.some(([value]) => value === filters[name])) filters[name] = ''
      choices(input, [['', label], ...options], filters[name])
    } else {
      input.type = 'search'
      input.placeholder = label
      input.value = filters[name] ?? ''
    }
    input.oninput = () => {
      filters[name] = input.value
      refresh()
    }
    bar.append(input)
  }
  if (!migrating) filter('query', kind === 'debt' ? 'Поиск по техдолгу' : 'Поиск по задачам')
  filter('team', 'Все команды', unique([filters.team, ...entries.map(i => i.team)]))
  if (!migrating) {
    filter('status', 'Все статусы', [['active', 'Все незавершённые'], ...Object.entries(statuses)])
    filter('assignee', 'Все исполнители', [[user.name, 'Мои (' + user.name + ')'], ...unique(entries.map(i => i.assignee).filter(a => a !== user.name))])
  }
  refresh()
}
