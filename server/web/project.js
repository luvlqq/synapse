import { readiness } from './releases.js'
import { editor, control, pair, consumerCount } from './work.js'

export function issueUrl({ title, description = '' }, provider, repository) {
  const parts = repository.split('/')
  if (
    !['github', 'gitlab'].includes(provider) ||
    repository.length > 512 ||
    parts.length < 2 ||
    (provider === 'github' && parts.length !== 2) ||
    /\.git$/i.test(repository) ||
    parts.some(p => !/^[a-zA-Z0-9._-]+$/.test(p) || p === '.' || p === '..')
  ) {
    throw new Error('Укажите группу и репозиторий без адреса сервера или .git.')
  }
  const github = provider === 'github'
  const url = new URL(
    github
      ? 'https://github.com/' + repository + '/issues/new'
      : 'https://gitlab.com/' + repository + '/-/work_items/new'
  )
  url.searchParams.set(github ? 'title' : 'issue[title]', title)
  url.searchParams.set(github ? 'body' : 'issue[description]', description)
  if (url.href.length > 8000) throw new Error('Описание слишком длинное для ссылки. Перенесите текст в трекер вручную.')
  return url.href
}

export function violations(catalog, policies) {
  const providers = new Map(catalog.contracts.map(c => [c.id, c.provider]))
  return catalog.links.flatMap(({ consumer, contract }) => {
    const rule = policies.find(p => p.consumer === consumer && p.provider === providers.get(contract))
    return rule ? [{ ...rule, contract }] : []
  })
}

export function serviceWork({ catalog, work }, id) {
  const contracts = new Set(catalog.contracts.filter(c => c.provider === id).map(c => c.id))
  return work.items.filter(
    i => i.status !== 'done' && (i.service === id || i.consumer === id || contracts.has(i.contract))
  )
}

export function accepted(catalog, id) {
  const objects = new Set([id])
  for (const c of catalog.contracts) if (c.provider === id) objects.add(c.id)
  for (const l of catalog.links) if (l.consumer === id) objects.add(l.contract)
  return catalog.decisions.filter(d => d.status === 'принято' && d.objects.some(value => objects.has(value)))
}

export function summary(snapshot, team) {
  const active = snapshot.work.items.filter(i => i.status !== 'done' && (!team || i.team === team))
  const points = snapshot.history.map(sample => {
    const counts = team ? sample.teams[team] : sample
    return {
      at: sample.at,
      revision: sample.revision,
      services: counts?.services ?? 0,
      tasks: counts?.tasks ?? 0,
      debt: counts?.debt ?? 0,
      gaps: counts?.gaps ?? 0
    }
  })
  return {
    points,
    mine: active.filter(i => i.kind === 'task' && i.assignee === snapshot.user.name),
    risks: active.filter(i => i.kind === 'debt' && i.priority === 'high')
  }
}

function button(ctx, title, action, style = 'quiet') {
  const node = ctx.el('button', title, style)
  node.type = 'button'
  node.onclick = action
  return node
}

function select(ctx, label, entries, value, onChange) {
  const node = ctx.el('select')
  node.setAttribute('aria-label', label)
  for (const [id, name] of entries) node.add(new Option(name, id))
  if (entries.some(([id]) => id === value)) node.value = value
  node.onchange = () => onChange(node.value)
  return node
}

export function suggestWork(ctx, issue) {
  const { snapshot, rules, openItem, el } = ctx
  const actions = el('div', '', 'suggestions')
  const { service, contract, consumer } = issue
  const subject = [service, contract].filter(Boolean).join(' · ')
  const title = ((rules[issue.rule] || 'Устранить запрещённую зависимость') + ' · ' + subject).slice(0, 240)
  for (const kind of ['task', 'debt']) {
    const found = snapshot.work.items.find(
      i =>
        i.kind === kind &&
        i.status !== 'done' &&
        i.title === title &&
        i.service === service &&
        i.contract === (contract || '') &&
        i.consumer === (consumer || '')
    )
    const text = kind === 'task' ? 'Задача' : 'Техдолг'
    if (found) actions.append(button(ctx, text + ' #' + found.id, () => openItem(found)))
    else if (snapshot.user.role !== 'viewer') {
      actions.append(
        button(ctx, '+ ' + text.toLowerCase(), () =>
          openItem({
            kind,
            title,
            service,
            contract: contract || '',
            consumer: consumer || '',
            description:
              issue.reason ||
              'Проверьте данные в источнике. После подтверждения обновите каталог и проверьте замечание повторно.'
          })
        )
      )
    }
  }
  return actions
}

function chart(ctx, points) {
  const { el } = ctx
  const node = el('div', '', 'history')
  const keys = [
    ['gaps', 'Пробелы каталога'],
    ['debt', 'Открытый долг'],
    ['tasks', 'Открытые задачи']
  ]
  const key = ctx.filters.series || 'gaps'
  const head = el('div', '', 'trend-head')
  for (const [id, label] of keys) {
    const tab = button(ctx, label, () => {
      ctx.filters.series = id
      node.replaceWith(chart(ctx, points))
      document.querySelector('.trend-head [aria-pressed=true]')?.focus()
    })
    tab.setAttribute('aria-pressed', id === key)
    head.append(tab)
  }
  node.append(head)
  if (points.length === 1) {
    node.append(
      el('p', 'Это первый снимок. График появится, когда изменится число сервисов, замечаний, задач или долгов.')
    )
    return node
  }
  const last = points.at(-1)
  const start = points[0]
  const max = Math.max(1, ...points.map(p => p[key]))
  const plot = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
  plot.classList.add('trend')
  plot.setAttribute('viewBox', '0 0 640 86')
  plot.setAttribute('preserveAspectRatio', 'none')
  plot.setAttribute('aria-hidden', 'true')
  const line = document.createElementNS(plot.namespaceURI, 'polyline')
  line.setAttribute(
    'points',
    points.map((p, i) => (i * 640) / (points.length - 1) + ',' + (80 - (p[key] * 74) / max)).join(' ')
  )
  plot.append(line)
  const captions = el('div', '', 'trend-head')
  const label = p => 'Ревизия ' + p.revision + ' · ' + p[key]
  captions.append(el('small', label(start)), el('small', label(last)))
  const details = el('details')
  details.append(el('summary', 'История изменений (' + points.length + ')'))
  const table = el('table')
  const headRow = el('tr')
  for (const text of ['Ревизия', 'Дата', 'Сервисы', 'Пробелы', 'Долг', 'Задачи']) headRow.append(el('th', text))
  table.append(headRow)
  for (const p of points.toReversed()) {
    const row = el('tr')
    for (const v of [p.revision, new Date(p.at).toLocaleString('ru-RU'), p.services, p.gaps, p.debt, p.tasks])
      row.append(el('td', String(v)))
    table.append(row)
  }
  details.append(table)
  node.append(plot, captions, details)
  return node
}

function overview(ctx, root, team) {
  const { snapshot, el, filters, go, openItem } = ctx
  const { catalog, releases, incidents, policies } = snapshot
  const { points, mine, risks } = summary(snapshot, team)
  const total = points.at(-1)
  const scope = id => !team || catalog.services.some(s => s.id === id && s.owner === team)
  const forbidden = violations(catalog, policies).filter(v => scope(v.consumer))
  const metrics = el('div', '', 'metrics')
  for (const [id, label, to] of [
    ['services', 'Сервисы', 'services'],
    ['gaps', 'Пробелы каталога', 'quality'],
    ['tasks', 'Открытые задачи', 'tasks'],
    ['debt', 'Техдолг', 'debt']
  ]) {
    const metric = button(
      ctx,
      '',
      () => {
        if (to === 'services') {
          document.getElementById('query').value = document.getElementById('stage').value = ''
          const owner = document.getElementById('owner')
          owner.value = team
          owner.dispatchEvent(new Event('input'))
        } else if (to === 'tasks' || to === 'debt') filters[to] = { team, status: 'active' }
        else filters.qualityTeam = team
        go(to)
      },
      'metric'
    )
    if (team && !total.services && (id === 'services' || id === 'gaps')) metric.disabled = true
    const value = el('strong', String(total[id]))
    const delta = total[id] - (points.at(-2)?.[id] ?? total[id])
    if (delta) value.append(el('span', (delta > 0 ? '+' : '') + delta, 'delta'))
    metric.append(el('span', label), value)
    metrics.append(metric)
  }
  root.append(metrics)
  if (!catalog.services.length) {
    const first = el('div', '', 'first-service')
    first.append(
      el('h2', 'Добавьте первый сервис'),
      el('p', 'Укажите владельца и репозиторий. Для нового сервиса можно выбрать готовый шаблон.')
    )
    if (snapshot.user.role !== 'viewer')
      first.append(
        button(
          ctx,
          'Создать сервис',
          () => {
            go('services')
            document.getElementById('add').click()
          },
          'primary'
        )
      )
    root.append(first)
  }
  const grid = el('div', '', 'overview-grid')
  const left = el('div')
  const right = el('div')
  grid.append(left, right)
  root.append(grid)
  left.append(el('h2', 'Динамика проекта'), chart(ctx, points))
  function row(parent, title, subtitle, action, status = '', style = '') {
    const node = button(ctx, '', action, 'brief')
    const name = el('span', title)
    name.append(el('small', subtitle))
    node.append(name, el('small', status, style))
    parent.append(node)
  }
  left.append(el('h2', 'Высокие риски'))
  const outages = incidents.filter(i => !i.postmortem.trim() && scope(i.service))
  const ranked = risks.map(item => ({ item, count: consumerCount(catalog, item) })).sort((a, b) => b.count - a.count)
  for (const { item, count } of ranked.slice(0, 5))
    row(left, item.title, item.team, () => openItem(item), 'Потребители · ' + count, 'gap')
  for (const i of outages.slice(0, 3))
    row(
      left,
      i.title,
      i.service,
      () => {
        filters.incidentsTeam = team
        filters.incident = i.id
        go('incidents')
      },
      'Нужен разбор',
      'gap'
    )
  if (forbidden.length)
    row(
      left,
      'Запрещённые зависимости',
      'Проверьте прямые связи',
      () => {
        filters.qualityTeam = team
        go('quality')
      },
      String(forbidden.length),
      'gap'
    )
  if (!risks.length && !outages.length && !forbidden.length) {
    left.append(el('small', 'Нет открытого долга высокого риска, неразобранных инцидентов или нарушений ограничений.'))
  }
  right.append(el('h2', 'Мои задачи'))
  if (!mine.length) right.append(el('small', 'На вас пока не назначены открытые задачи.'))
  for (const item of mine.sort(byDue).slice(0, 5))
    row(right, item.title, item.team, () => openItem(item), item.due || 'Без срока')
  if (mine.length > 5)
    right.append(
      button(ctx, 'Все мои задачи', () => {
        filters.tasks = { team, assignee: snapshot.user.name, status: 'active' }
        go('tasks')
      })
    )
  if (snapshot.user.role !== 'viewer')
    right.append(button(ctx, '+ Создать задачу', () => openItem({ team, assignee: snapshot.user.name })))
  right.append(el('h2', 'Ближайшие релизы'))
  const upcoming = releases
    .filter(r => !team || r.services.some(s => s.team === team))
    .filter(r => !readiness(r, snapshot).ready)
    .sort(byDue)
  if (!upcoming.length) right.append(el('small', 'Нет релизов с незавершёнными проверками или работами.'))
  for (const r of upcoming.slice(0, 5)) {
    const state = readiness(r, snapshot)
    row(
      right,
      r.title,
      r.due || 'Дата не указана',
      () => {
        filters.releaseId = r.id
        go('releases')
      },
      'Проверки · ' + state.pending + ' / Работы · ' + state.blockers,
      'gap'
    )
  }
  right.append(button(ctx, 'Открыть релизы', () => go('releases')))
  right.append(
    el('h2', 'С чего начать'),
    button(ctx, 'Изучить сервисы и их связи', () => go('guide'))
  )
}

function byDue(a, b) {
  return (a.due || '9999-12-31').localeCompare(b.due || '9999-12-31') || b.id - a.id
}

function incidentEditor(ctx, item = {}) {
  const {
    el,
    snapshot: { catalog, revision }
  } = ctx
  const { dialog, form } = editor(ctx, item.id ? 'Разбор инцидента' : 'Новый инцидент')
  const field = (label, name, type, max) => control(el, label, name, item[name] ?? '', type, max)
  const title = field('Название', 'title', 'text', 180)
  const date = field('Дата', 'date', 'date')
  if (!item.id) date.lastChild.value = new Date().toLocaleDateString('sv-SE')
  const services = catalog.services.map(s => [s.id, s.name])
  const decisions = catalog.decisions.map(d => [d.id, d.title])
  const service = field('Сервис', 'service', [['', 'Выберите сервис'], ...services])
  const decision = field('Связанное решение', 'decision', [['', 'Не выбрано'], ...decisions])
  const impact = field('Что произошло и кого затронуло', 'impact', 'textarea', 2000)
  const analysis = field('Разбор, причина и меры предотвращения', 'postmortem', 'textarea', 6000)
  analysis.lastChild.rows = 5
  for (const label of [title, date, service, impact]) label.lastChild.required = true
  const save = el('button', 'Сохранить', 'primary')
  form.append(title, pair(el, date, service), decision, impact, analysis, save)
  form.onsubmit = e => {
    e.preventDefault()
    const change = { action: 'incident', id: item.id, ...Object.fromEntries(new FormData(form)) }
    ctx.run(save, async () => {
      if (revision !== ctx.snapshot.revision)
        throw new Error('Данные изменились. Скопируйте правки и откройте инцидент заново.')
      await ctx.mutate('/project', { change })
      dialog.close()
    })
  }
  dialog.showModal()
}

function settings(ctx, root) {
  const { snapshot, el } = ctx
  const { catalog, policies, repositories } = snapshot
  const admin = snapshot.user.role === 'admin'
  root.append(
    el('h2', 'Архитектурные ограничения'),
    el('p', 'Запретите прямую зависимость от потребителя к поставщику. Совпадения появятся в разделе «Качество».')
  )
  if (admin && catalog.services.length > 1) {
    const form = el('form', '', 'toolbar')
    const options = [['', 'Выберите сервис'], ...catalog.services.map(s => [s.id, s.name])]
    const add = el('button', 'Запретить связь', 'primary')
    form.append(
      control(el, 'Потребитель', 'consumer', '', options),
      control(el, 'Поставщик', 'provider', '', options),
      control(el, 'Причина', 'reason', '', 'text', 500),
      add
    )
    for (const field of form.querySelectorAll('input,select')) field.required = true
    form.onsubmit = e => {
      e.preventDefault()
      const change = { action: 'restrict', ...Object.fromEntries(new FormData(form)) }
      ctx.run(add, () => ctx.mutate('/project', { change }))
    }
    root.append(form)
  } else if (admin) root.append(el('small', 'Для ограничения нужны два сервиса.'))
  for (const p of policies) {
    const row = el('div', '', 'project-row')
    const text = el('strong', p.consumer + ' → ' + p.provider)
    text.append(el('small', p.reason))
    row.append(text)
    if (admin)
      row.append(
        button(
          ctx,
          'Снять запрет',
          e => {
            if (confirm('Разрешить связь ' + p.consumer + ' → ' + p.provider + '?')) {
              ctx.run(e.currentTarget, () =>
                ctx.mutate('/project', { change: { action: 'allow', consumer: p.consumer, provider: p.provider } })
              )
            }
          },
          'danger'
        )
      )
    root.append(row)
  }
  if (!policies.length) root.append(el('small', 'Ограничений пока нет.'))
  root.append(
    el('h3', 'Репозитории для сравнения версий'),
    el('p', repositories.join(', ') || 'Нет подключённых репозиториев. Для релиза можно выбрать контракты вручную.'),
    el('small', 'Список локальных репозиториев настраивается на сервере через SYNAPSE_REPOSITORIES.'),
    el('h3', 'Внешние трекеры'),
    el(
      'p',
      'Укажите ссылку в задаче или записи техдолга. Открыть черновик в GitHub или GitLab можно из сохранённой карточки.'
    ),
    el('h3', 'О проекте'),
    el('p', catalog.project.name + ' · ' + catalog.project.id),
    el('code', snapshot.version + ' · ревизия ' + snapshot.revision)
  )
}

function serviceGuide(ctx, root, header, map) {
  const {
    el,
    link,
    snapshot: { catalog },
    filters,
    go
  } = ctx
  const services = new Map(catalog.services.map(s => [s.id, s]))
  const selected = services.get(filters.focus) ?? catalog.services[0]
  if (!selected) {
    root.append(
      el('p', 'В проекте ещё нет сервисов.'),
      button(ctx, 'Открыть каталог', () => go('services'))
    )
    return
  }
  const choose = id => {
    filters.focus = id
    go(map ? 'map' : 'guide')
  }
  header.append(
    select(
      ctx,
      'Сервис',
      catalog.services.map(s => [s.id, s.name]),
      selected.id,
      choose
    )
  )
  const contracts = new Map(catalog.contracts.map(c => [c.id, c]))
  const edges = catalog.links.map(l => ({ ...l, provider: contracts.get(l.contract).provider }))
  const incoming = edges.filter(l => l.provider === selected.id)
  const outgoing = edges.filter(l => l.consumer === selected.id)
  if (map) {
    root.append(
      el('p', 'Стрелки ведут от потребителя к поставщику. Выберите соседний сервис, чтобы увидеть его связи.')
    )
    const graph = el('div', '', 'flow')
    function lane(title, links, direction) {
      const col = el('div')
      col.append(el('small', title))
      for (const l of links) {
        const s = services.get(l[direction])
        const node = button(ctx, s.name, () => choose(s.id), 'flow-node')
        node.append(el('small', contracts.get(l.contract).name), el('small', s.owner))
        col.append(node)
      }
      if (!links.length) col.append(el('p', 'Нет записей'))
      return col
    }
    const center = el('div', '', 'flow-center')
    center.append(
      el('strong', selected.name),
      el('small', selected.owner),
      button(ctx, 'В каталог', () => ctx.service(selected.id))
    )
    graph.append(
      lane('Потребители', incoming, 'consumer'),
      el('span', '→'),
      center,
      el('span', '→'),
      lane('Поставщики', outgoing, 'provider')
    )
    root.append(graph)
  } else {
    root.append(el('h2', selected.name), el('p', selected.purpose), el('small', 'Команда · ' + selected.owner))
    const actions = el('div', '', 'links')
    for (const [label, url] of [
      ['Репозиторий', selected.repo],
      ['Документация', selected.docs],
      ['Для дежурного', selected.runbook]
    ]) {
      if (url) actions.append(link(label, url))
    }
    root.append(actions, el('h3', 'Изучите принятые решения'))
    const decisions = accepted(catalog, selected.id)
    for (const d of decisions)
      root.append(
        button(ctx, d.title, () => {
          filters.decision = d.id
          go('decisions')
        })
      )
    if (!decisions.length) root.append(el('small', 'В каталоге нет решений для этого сервиса и его связей.'))
    root.append(
      el('h3', 'Разберите вызовы вместе с командой'),
      button(ctx, 'Показать на карте', () => {
        filters.focus = selected.id
        go('map')
      })
    )
  }
  for (const l of incoming.concat(outgoing)) {
    const row = el('div', '', 'project-row')
    const title = el('span', l.consumer + ' → ' + l.provider)
    title.append(el('small', 'Связь проверена ' + l.verified))
    row.append(
      title,
      button(ctx, contracts.get(l.contract).name, () => {
        filters.contract = l.contract
        go('contracts')
      }),
      link('Вызов', l.source)
    )
    root.append(row)
  }
  if (!map) {
    root.append(el('h3', 'Выберите первую задачу'))
    const tasks = serviceWork(ctx.snapshot, selected.id).filter(i => i.kind === 'task')
    for (const i of tasks) root.append(button(ctx, '#' + i.id + ' ' + i.title, () => ctx.openItem(i)))
    if (!tasks.length)
      root.append(
        button(ctx, 'Посмотреть пробелы в описании', () => {
          filters.qualityTeam = selected.owner
          go('quality')
        })
      )
  }
}

function contracts(ctx, root, header) {
  const {
    el,
    link,
    snapshot: { catalog, user },
    filters,
    go
  } = ctx
  const all = catalog.contracts
  if (!all.length) return root.append(el('p', 'В каталоге пока нет контрактов.'))
  const c = all.find(c => c.id === filters.contract) ?? all[0]
  header.append(
    select(
      ctx,
      'Контракт',
      all.map(i => [i.id, i.name + ' · ' + i.provider]),
      c.id,
      id => {
        filters.contract = id
        go('contracts')
      }
    )
  )
  root.append(
    el('h2', c.name),
    el('p', [c.kind.toUpperCase(), c.schema || 'Версия не указана', c.provider].join(' · ')),
    link('Определение', c.source),
    el('h3', 'Потребители и проверки QA')
  )
  const links = catalog.links.filter(l => l.contract === c.id)
  if (!links.length) root.append(el('small', 'Потребители не указаны.'))
  for (const l of links) {
    const row = el('div', '', 'project-row')
    row.append(
      button(ctx, l.consumer, () => ctx.service(l.consumer)),
      link('Вызов', l.source)
    )
    if (user.role !== 'viewer')
      row.append(
        button(ctx, '+ Задача', () => ctx.openItem({ service: l.consumer, contract: c.id, consumer: l.consumer }))
      )
    root.append(row)
    const checks = catalog.checks.filter(t => t.contract === c.id && t.consumer === l.consumer)
    if (!checks.length) root.append(el('small', 'Проверка не описана.', 'gap'))
    for (const check of checks) {
      const dl = el('dl')
      for (const [label, value] of [
        ['Условие', check.given],
        ['Действие', check.action],
        ['Ожидание', check.expected]
      ])
        dl.append(el('dt', label), el('dd', value))
      if (check.test) dl.append(el('dt', 'Тест'), link('Открыть', check.test))
      root.append(dl)
    }
  }
}

const names = {
  overview: 'Обзор',
  quality: 'Качество',
  map: 'Карта связей',
  contracts: 'Контракты',
  decisions: 'Решения',
  incidents: 'Инциденты',
  guide: 'Знакомство с проектом',
  settings: 'Настройки'
}

export function renderProject(ctx, page, root) {
  const { el, link, snapshot, filters, go, openItem } = ctx
  const { catalog, user, quality, policies, incidents } = snapshot
  const header = el('header')
  header.append(el('h1', names[page]))
  root.replaceChildren(header)
  root.classList.add('project-view')
  const canEdit = user.role !== 'viewer'
  const owners = new Map(catalog.services.map(s => [s.id, s.owner]))
  const teams = new Set(owners.values())
  if (page === 'overview') for (const i of snapshot.work.items) if (i.team) teams.add(i.team)
  const key = page + 'Team'
  const team = teams.has(filters[key]) ? filters[key] : ''
  if (['quality', 'overview', 'incidents'].includes(page)) {
    const choices = [['', 'Все команды'], ...[...teams].sort().map(t => [t, t])]
    header.append(
      select(ctx, 'Команда', choices, team, value => {
        filters[key] = value
        go(page)
      })
    )
  }
  if (page === 'overview') return overview(ctx, root, team)
  if (page === 'settings') return settings(ctx, root)
  if (page === 'guide' || page === 'map') return serviceGuide(ctx, root, header, page === 'map')
  if (page === 'contracts') return contracts(ctx, root, header)
  if (page === 'quality') {
    root.append(el('p', 'Замечания отражают полноту описания. Проверьте источник перед созданием записи техдолга.'))
    const issues = [...violations(catalog, policies).map(v => ({ ...v, service: v.consumer })), ...quality].filter(
      q => !team || owners.get(q.service) === team
    )
    if (!issues.length) root.append(el('small', 'Замечаний по текущим правилам нет.', 'good'))
    for (const q of issues) {
      const row = el('div', '', 'project-row')
      const detail = el('span', ctx.rules[q.rule] || 'Запрещённая зависимость · ' + q.reason)
      detail.append(el('small', [owners.get(q.service), q.contract].filter(Boolean).join(' · ')))
      row.append(
        detail,
        button(ctx, q.service, () => ctx.service(q.service)),
        suggestWork(ctx, q)
      )
      root.append(row)
    }
  }
  if (page === 'decisions') {
    const list = catalog.decisions
    if (!list.length) return root.append(el('p', 'Решения загружаются из папки decisions в репозитории каталога.'))
    const d = list.find(i => i.id === filters.decision) ?? list[0]
    header.append(
      select(
        ctx,
        'Решение',
        list.map(i => [i.id, i.title]),
        d.id,
        id => {
          filters.decision = id
          go(page)
        }
      )
    )
    root.append(el('h2', d.title), el('p', [d.author, d.date, d.status].join(' · ')), link('Источник', d.source))
    for (const [label, value] of [
      ['Причина', d.reason],
      ['Решение', d.decision],
      ['Заменено', d.replacement]
    ]) {
      if (value) root.append(el('h3', label), el('p', value, 'project-text'))
    }
    root.append(el('h3', 'Связанные объекты'))
    for (const id of d.objects)
      root.append(
        button(ctx, id, () => {
          if (owners.has(id)) ctx.service(id)
          else {
            filters.contract = id
            go('contracts')
          }
        })
      )
    for (const i of snapshot.work.items.filter(i => i.decision === d.id))
      root.append(button(ctx, '#' + i.id + ' ' + i.title, () => openItem(i)))
    if (canEdit) root.append(button(ctx, '+ Задача по решению', () => openItem({ decision: d.id })))
  }
  if (page === 'incidents') {
    if (canEdit && catalog.services.length)
      header.append(button(ctx, 'Новый инцидент', () => incidentEditor(ctx), 'primary'))
    const list = incidents
      .filter(i => !team || owners.get(i.service) === team)
      .sort((a, b) => b.date.localeCompare(a.date) || b.id - a.id)
    if (!list.length)
      root.append(
        el('small', catalog.services.length ? 'Нет зарегистрированных инцидентов.' : 'Сначала добавьте сервис.')
      )
    for (const i of list) {
      const note = el('details', '', 'incident')
      note.open = filters.incident === i.id
      const label = el('summary', i.title)
      label.append(
        el('small', [i.date, i.service, i.postmortem.trim() ? 'Разбор добавлен' : 'Нужен разбор'].join(' · '))
      )
      note.append(label, el('p', i.impact, 'project-text'), el('p', i.postmortem, 'project-text'))
      if (i.decision) {
        const decision = catalog.decisions.find(d => d.id === i.decision)
        note.append(
          decision
            ? button(ctx, decision.title, () => {
                filters.decision = i.decision
                go('decisions')
              })
            : el('small', i.decision)
        )
      }
      if (canEdit)
        note.append(
          pair(
            el,
            button(ctx, 'Изменить', () => incidentEditor(ctx, i), ''),
            button(
              ctx,
              'Создать задачу',
              () =>
                openItem({
                  service: owners.has(i.service) ? i.service : '',
                  decision: catalog.decisions.some(d => d.id === i.decision) ? i.decision : '',
                  title: 'Инцидент #' + i.id + ' · ' + i.title,
                  description: [i.impact, i.postmortem].filter(Boolean).join('\n').slice(0, 8000)
                }),
              'primary'
            )
          )
        )
      root.append(note)
    }
  }
}
