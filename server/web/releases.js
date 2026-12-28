import { control, editor, pair } from './work.js'

export function readiness(release, snapshot) {
  const services = new Set(release.services.map(service => service.id))
  const contracts = new Set([...release.contracts, ...release.checks.map(c => c.contract).filter(Boolean)])
  const open = snapshot.work.items.filter(item => item.status !== 'done' && (!item.release || item.release === release.id))
  const related = item => item.release === release.id || services.has(item.service) ||
    services.has(item.consumer) || contracts.has(item.contract)
  const tasks = open.filter(item => item.kind === 'task' && related(item))
  const linked = new Set(tasks.map(task => task.debt))
  const debt = open.filter(item => item.kind === 'debt' && (related(item) || linked.has(item.id)))
  const pending = release.checks.filter(check => !check.actor)
  const blockers = open.filter(item => item.release === release.id).length
  const ready = !!release.checks.length && !pending.length && !blockers
  return {
    ready, label: ready ? 'Проверки завершены' : 'Требует внимания',
    pending: pending.length, blockers,
    risks: pending.filter(check => check.risk || check.kind === 'risk').length,
    unknown: pending.filter(check => check.kind === 'unknown').length,
    tasks, debt
  }
}

function taskTitle(step, index) {
  const action = step.kind === 'qa' ? 'Проверить ' : ''
  const title = 'Пункт ' + (index + 1) + ' · ' + action + step.title
  return [...title.replace(/[\x00-\x1f\x7f-\x9f]/g, ' ')].slice(0, 240).join('').trim()
}

export function releaseTask(release, index, catalog) {
  const step = release.checks[index]
  const service = catalog.services.some(s => s.id === step.service) ? step.service : ''
  const contract = catalog.contracts.some(c => c.id === step.contract) ? step.contract : ''
  const consumer = catalog.links.some(l => l.consumer === step.consumer && l.contract === contract) ? step.consumer : ''
  const priority = step.risk || step.kind === 'unknown' ? 'high' : 'medium'
  const description = [release.title, [step.contract, step.consumer].filter(Boolean).join(' → '),
    step.title, step.description, step.test].filter(Boolean).join('\n')
  return {
    kind: 'task', priority, due: release.due, release: release.id,
    title: taskTitle(step, index),
    description: [...description].slice(0, 8000).join(''),
    service, contract, consumer, team: step.team
  }
}

function newRelease(ctx) {
  const { snapshot, el } = ctx
  const { dialog, form } = editor(ctx, 'Новый релиз')
  form.className = 'release-form'
  const title = control(el, 'Название релиза', 'title', '', 'text', 160)
  title.lastChild.required = true
  const due = control(el, 'Дата выпуска', 'due', '', 'date')
  const sources = [['', 'Выбрать контракты вручную'], ...snapshot.repositories.map(name => [name, 'Git · ' + name])]
  const source = control(el, 'Источник изменений', 'repository', snapshot.repositories[0] || '', sources)
  const base = control(el, 'Базовая версия', 'from', 'HEAD~1', 'text', 256)
  const head = control(el, 'Новая версия', 'to', 'HEAD', 'text', 256)
  const versions = pair(el, base, head)
  const hint = el('small', 'Укажите локальные ветки, теги или хеши коммитов. Результат сравнения увидят все участники проекта.')
  const list = el('fieldset')
  list.append(el('legend', 'Изменённые контракты'))
  for (const contract of snapshot.catalog.contracts) {
    const box = el('input')
    box.type = 'checkbox'
    box.name = 'contracts'
    box.value = contract.id
    const label = el('label')
    label.append(box, contract.name + ' · ' + contract.provider + ' (' + contract.id + ')')
    list.append(label)
  }
  if (!snapshot.catalog.contracts.length) list.append(el('small', 'В каталоге пока нет контрактов.'))
  const submit = el('button', 'Составить план проверок', 'primary')
  source.lastChild.onchange = () => {
    const git = !!source.lastChild.value
    list.hidden = list.disabled = git
    versions.hidden = hint.hidden = !git
    base.lastChild.disabled = head.lastChild.disabled = !git
    base.lastChild.required = head.lastChild.required = git
    submit.disabled = !git && !snapshot.catalog.contracts.length
  }
  source.lastChild.onchange()
  form.append(pair(el, title, due), source, versions, hint, list, submit)
  form.onsubmit = event => {
    event.preventDefault()
    const data = new FormData(form)
    const fields = { ...Object.fromEntries(data), contracts: data.getAll('contracts') }
    ctx.run(submit, async () => {
      if (!fields.repository && !fields.contracts.length) throw new Error('Выберите хотя бы один контракт.')
      await ctx.mutate('/releases', fields)
      dialog.close()
    })
  }
  dialog.showModal()
}

const checkKinds = { risk: 'Риск совместимости', change: 'Изменение', unknown: 'Уточнить вручную', qa: 'Проверка QA' }
const roles = { provider: 'Поставщик', direct: 'Потребитель', indirect: 'Косвенная связь' }

function checkRow(ctx, release, index, tasks) {
  const { el, snapshot } = ctx
  const item = release.checks[index]
  const row = el('div', '', 'release-step')
  const details = el('div')
  const risk = item.risk && item.kind === 'unknown' ? 'Риск · уточнить вручную' : checkKinds[item.kind]
  const marker = item.actor ? 'good' : item.risk ? 'work-high' : item.kind === 'unknown' ? 'gap' : ''
  const caption = [index + 1 + '. ' + risk, item.team, item.kind !== 'qa' && item.contract].filter(Boolean).join(' · ')
  details.append(el('small', caption, marker), el('strong', item.title), el('p', item.description))
  if (item.test) details.append(ctx.link('Автотест', item.test))
  if (item.actor) details.append(el('small', 'Подтверждено · ' + item.actor + ' · ' + new Date(item.at).toLocaleString('ru-RU'), 'good'))
  row.append(details)
  if (snapshot.user.role !== 'viewer') {
    const actions = el('div', '', 'release-actions')
    const mark = el('button', item.actor ? 'Снять отметку' : 'Подтвердить')
    mark.dataset.check = index
    mark.setAttribute('aria-label', mark.textContent + ' · ' + item.title)
    mark.onclick = () => ctx.run(mark, async () => {
      await ctx.mutate('/releases/' + release.id + '/check', { index, done: !item.actor })
      document.querySelector('.release-step [data-check="' + index + '"]')?.focus({ preventScroll: true })
    })
    actions.append(mark)
    if (!item.actor) {
      const title = taskTitle(item, index)
      const task = tasks.find(t => t.release === release.id && t.title === title && t.contract === item.contract && t.service === item.service)
      const assign = el('button', task ? 'Задача #' + task.id : 'Создать задачу', 'release-link')
      assign.setAttribute('aria-label', assign.textContent + ' · ' + item.title)
      assign.onclick = () => ctx.openItem(task ?? releaseTask(release, index, snapshot.catalog))
      actions.append(assign)
    }
    row.append(actions)
  }
  return row
}

function scope(ctx, release, status) {
  const { el } = ctx
  const list = el('div', '', 'release-scope')
  const teams = new Set(release.services.map(service => service.team))
  list.append(el('h3', 'Сервисы · ' + release.services.length + ' / Команды · ' + teams.size))
  if (!release.services.length) list.append(el('small', 'Нет однозначной связи с каталогом.'))
  for (const role of Object.keys(roles)) {
    for (const service of release.services.filter(s => s.role === role)) {
      const note = el('div', '', 'release-service')
      const present = ctx.snapshot.catalog.services.some(s => s.id === service.id)
      const name = el(present ? 'button' : 'strong', service.name, 'release-link')
      if (present) name.onclick = () => ctx.service(service.id)
      note.append(name, el('small', roles[role] + ' · ' + service.team))
      list.append(note)
    }
  }
  list.append(el('h3', 'Задачи · ' + status.tasks.length + ' / Техдолг · ' + status.debt.length))
  if (!status.tasks.length && !status.debt.length) list.append(el('small', 'Связанных открытых записей нет.'))
  for (const item of [...status.tasks, ...status.debt]) {
    const button = el('button', '#' + item.id + ' ' + item.title, 'release-link')
    button.onclick = () => ctx.openItem(item)
    const context = item.release ? 'К релизу' : 'Для сведения'
    list.append(button, el('small', [item.kind === 'task' ? 'Задача' : 'Техдолг', context, item.assignee || item.team].filter(Boolean).join(' · ')))
  }
  return list
}

export function renderReleases(ctx, container) {
  const { snapshot, el, filters } = ctx
  const { releases } = snapshot
  const release = releases.find(r => r.id === filters.releaseId) ?? releases.at(-1)
  const header = el('header', '', 'release-header')
  header.append(el('h1', 'Релизы'))
  if (release) {
    const picker = el('select')
    picker.setAttribute('aria-label', 'Выберите релиз')
    for (const r of [...releases].reverse()) picker.add(new Option('#' + r.id + ' · ' + r.title, r.id))
    picker.value = release.id
    picker.onchange = () => {
      filters.releaseId = Number(picker.value)
      renderReleases(ctx, container)
      container.querySelector('.release-header select').focus()
    }
    header.append(picker)
  }
  const canCreate = snapshot.catalog.contracts.length || snapshot.repositories.length
  if (snapshot.user.role !== 'viewer' && canCreate) {
    const add = el('button', 'Новый релиз', 'primary')
    add.onclick = () => newRelease(ctx)
    header.append(add)
  }
  container.replaceChildren(header)
  if (!release) {
    const text = canCreate ? 'План проверок появится после создания первого релиза.' :
      'Добавьте контракты в каталог или попросите администратора подключить локальный репозиторий.'
    container.append(el('p', text, 'work-empty'))
    return
  }
  const status = readiness(release, snapshot)
  const total = release.checks.length
  const done = total - status.pending
  const summary = el('div', '', 'release-summary')
  const line = el('div')
  line.append(el('h2', release.title), el('strong', status.label, status.ready ? 'good' : 'gap'))
  const source = release.repository ? 'Git · ' + release.repository : 'Ручной выбор'
  summary.append(line, el('small', [source, 'Контрактов · ' + release.contracts.length,
    release.due && 'Выпуск ' + release.due].filter(Boolean).join('   /   ')))
  if (release.repository) {
    summary.append(el('code', release.from + ' → ' + release.to),
      el('small', 'Изменено файлов · ' + release.files + '. Пропущено · ' + release.skipped + '. Статический анализ может быть неполным.'))
  }
  if (release.version !== snapshot.version) summary.append(el('small', 'Каталог изменился. План составлен по версии ' + release.version + '.', 'gap'))
  const progress = el('progress')
  progress.max = total
  progress.value = done
  progress.setAttribute('aria-label', 'Подтверждённые проверки')
  const qa = release.checks.filter(check => check.kind === 'qa' && !check.actor).length
  const counts = el('div')
  counts.setAttribute('role', 'status')
  counts.append(el('strong', 'Подтверждено ' + done + ' из ' + total),
    el('span', 'Риски · ' + status.risks, status.risks ? 'work-high' : ''),
    el('span', 'Уточнить · ' + status.unknown),
    el('span', 'Ожидают QA · ' + qa), el('span', 'Блокируют выпуск · ' + status.blockers))
  summary.append(progress, counts)
  const body = el('div', '', 'release-body')
  const plan = el('div')
  plan.append(el('h3', 'План проверок'),
    el('small', 'Подтвердите результат каждого пункта вручную и закройте привязанные к релизу задачи и техдолг.'))
  release.checks.forEach((_, index) => plan.append(checkRow(ctx, release, index, status.tasks)))
  body.append(plan, scope(ctx, release, status))
  container.append(summary, body)
}
