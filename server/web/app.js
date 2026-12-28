import { issueUrl, renderProject, serviceWork, suggestWork } from './project.js'
import { openItem, renderWork } from './work.js'
import { renderReleases } from './releases.js'

export function filterServices(services, query, owner, lifecycle) {
  const term = query.trim().toLowerCase()
  return services.filter(s =>
    (!owner || s.owner === owner) &&
    (!lifecycle || s.lifecycle === lifecycle) &&
    (!term || [s.id, s.name, s.owner, s.purpose, s.system, ...(s.aliases ?? [])]
      .some(value => value?.toLowerCase().includes(term))))
}

export function safeLink(value) {
  if (!/^https?:\/\//i.test(value)) return
  try {
    const url = new URL(value)
    if (!url.username && !url.password) return url.href
  } catch {
    return
  }
}

export function session(token, expired) {
  const controller = new AbortController()
  const { signal } = controller
  function close() {
    token = ''
    controller.abort()
  }
  async function request(path, method = 'GET', body, download = false) {
    signal.throwIfAborted()
    const headers = { Authorization: 'Bearer ' + token }
    if (body) headers['Content-Type'] = 'application/json'
    const response = await fetch('/api' + path, {
      method, headers, body: JSON.stringify(body), signal, cache: 'no-store', redirect: 'error'
    })
    signal.throwIfAborted()
    if (response.status === 401) {
      close()
      expired()
      signal.throwIfAborted()
    }
    const result = await (response.ok && download ? response.blob() : response.json())
    signal.throwIfAborted()
    if (!response.ok) throw new Error(result.error || 'Запрос не выполнен.')
    return result
  }
  return {
    request, close, signal,
    changeRole: ({ name, revision }, role) => request('/users/' + encodeURIComponent(name), 'PUT', { role, revision }),
    revokeAccess: ({ name, revision }) => request('/users/' + encodeURIComponent(name), 'DELETE', { revision }),
    removeService: (id, revision) => request('/services/' + encodeURIComponent(id), 'DELETE', { revision })
  }
}

export function servicePayload({ template, aliases, ...fields }, revision) {
  const service = { aliases: aliases.split(',').map(s => s.trim()).filter(Boolean) }
  for (const [field, value] of Object.entries(fields)) {
    if (value.trim()) service[field] = value.trim()
  }
  service.repo ||= 'repo://' + service.id
  return { service, template: template || null, revision }
}

export function canEditService(snapshot, id) {
  return ['admin', 'editor'].includes(snapshot.user.role) &&
    (id === undefined || snapshot.editable.includes(id))
}

export function canRemoveService(snapshot, id) {
  return snapshot.user.role === 'admin' && snapshot.editable.includes(id)
}

export function canExportCatalog(catalog) {
  return catalog.services.length > 0
}

const roles = { viewer: 'Наблюдатель', editor: 'Редактор', admin: 'Администратор' }
const stages = { production: 'В эксплуатации', experimental: 'Эксперимент', deprecated: 'Устарел' }
const actions = {
  'task.create': 'Создание задачи', 'task.update': 'Изменение задачи', 'task.comment': 'Комментарий к задаче',
  'debt.create': 'Регистрация долга', 'debt.update': 'Изменение долга', 'debt.comment': 'Комментарий к долгу',
  'migration.start': 'Начало миграции', 'migration.progress': 'Ход миграции',
  'release.create': 'Создание релиза', 'release.check': 'Проверка релиза',
  'policy.add': 'Запрет зависимости', 'policy.remove': 'Отмена запрета',
  'incident.create': 'Регистрация инцидента', 'incident.update': 'Изменение инцидента',
  'integration.issue': 'Проверка внешней задачи',
  init: 'Инициализация портала', 'rotate-admin': 'Замена токена администратора',
  'service.create': 'Добавление сервиса', 'service.update': 'Изменение сервиса',
  'service.delete': 'Отмена регистрации сервиса',
  'git.sync': 'Обновление из Git', 'integration.preview': 'Просмотр репозитория',
  'user.create': 'Выдача доступа', 'user.role': 'Смена роли', 'user.delete': 'Отзыв доступа'
}
const rules = {
  missing_owner: 'Укажите ответственную команду',
  local_repo: 'Замените локальную ссылку на репозиторий',
  missing_docs: 'Добавьте документацию',
  missing_runbook: 'Добавьте инструкцию для дежурного',
  missing_schema: 'Укажите версию схемы',
  no_consumers: 'Проверьте список потребителей',
  missing_qa: 'Опишите сценарий QA',
  missing_test: 'Укажите ссылку на автотест'
}
const $ = id => document.getElementById(id)
function el(tag, text, className) {
  const node = document.createElement(tag)
  if (text) node.textContent = text
  if (className) node.className = className
  return node
}
function link(label, target) {
  const url = safeLink(target)
  if (!url) return el('code', target)
  const a = el('a', label)
  a.href = url
  a.target = '_blank'
  a.rel = 'noopener noreferrer'
  return a
}
function options(select, choices) {
  for (const [value, label] of Object.entries(choices)) select.add(new Option(label, value))
}
function data(form) {
  return Object.fromEntries(new FormData(form))
}
function message(error) {
  if (error instanceof TypeError || error instanceof SyntaxError) return 'Нет ответа от сервера. Проверьте соединение и повторите запрос.'
  return error.message
}

function dashboard(api, initial, leave) {
  const root = $('portal')
  const directory = $('directory')
  const details = $('details')
  const modal = $('create')
  const form = $('service')
  let current, selected, gaps, editing
  let page = 'overview'
  const tabs = root.querySelectorAll('nav button')
  const ctx = {
    get snapshot() { return current },
    el, link, run, go, issueUrl, rules, filters: {},
    openItem: fields => openItem(ctx, fields),
    service(id) {
      $('query').value = $('stage').value = $('owner').value = ''
      go('services')
      listServices()
      const service = current.catalog.services.find(s => s.id === id)
      if (service) inspect(service)
    },
    async mutate(path, fields) {
      const result = await api.request(path, 'POST', { ...fields, revision: current.revision })
      if (path === '/releases') ctx.filters.releaseId = result.id
      if (fields.change?.action === 'incident') ctx.filters.incident = result.id
      await refresh()
      return result
    },
    save: change => ctx.mutate('/work', { change }),
    issueState: id => api.request('/work/' + id + '/issue', 'POST', { revision: current.revision })
  }

  // A single mutation at a time keeps the visible revision in step with the server.
  let pending = false
  async function run(button, task) {
    if (pending) return
    const alert = root.querySelector('dialog[open] [role=alert]') ?? $('error')
    alert.textContent = ''
    pending = true
    button.disabled = true
    root.setAttribute('aria-busy', 'true')
    try {
      await task()
    } catch (error) {
      if (!api.signal.aborted) {
        const warning = root.querySelector('dialog[open] [role=alert]') ?? $('error')
        warning.textContent = message(error)
        warning.scrollIntoView({ block: 'nearest' })
      }
    } finally {
      button.disabled = false
      pending = false
      root.removeAttribute('aria-busy')
    }
  }

  async function download(path, filename) {
    const blob = await api.request(path, 'GET', undefined, true)
    const a = el('a')
    a.href = URL.createObjectURL(blob)
    a.download = filename
    a.click()
    setTimeout(() => URL.revokeObjectURL(a.href), 5000)
  }

  function showService(service) {
    selected = service
    details.replaceChildren()
    details.hidden = !service
    if (!service) {
      directory.classList.remove('inspecting')
      return
    }
    const back = el('button', '‹ Все сервисы', 'back')
    back.onclick = () => {
      directory.classList.remove('inspecting')
      $('list').querySelector('[aria-current]')?.focus()
    }
    const { id } = service
    const facts = el('dl')
    for (const [field, value] of [
      ['Команда', service.owner], ['Система', service.system], ['Стадия', stages[service.lifecycle]],
      ['Псевдонимы', service.aliases?.join(', ')]
    ]) {
      if (value) facts.append(el('dt', field), el('dd', value))
    }
    const resources = el('div', '', 'links')
    for (const [label, url] of [['Репозиторий', service.repo], ['Документация', service.docs], ['Для дежурного', service.runbook]]) {
      if (url) resources.append(link(label, url))
    }
    details.append(back, el('h2', service.name), el('code', id), el('p', service.purpose), facts, resources)
    const controls = el('div', '', 'links')
    if (canEditService(current, id)) {
      const edit = el('button', 'Изменить')
      edit.onclick = () => openService(service)
      controls.append(edit)
    }
    if (canEditService(current)) {
      const task = el('button', 'Задача')
      task.onclick = () => ctx.openItem({ service: id })
      const debt = el('button', 'Техдолг')
      debt.onclick = () => ctx.openItem({ kind: 'debt', service: id })
      controls.append(task, debt)
    }
    if (canEditService(current) && Object.hasOwn(current.templates, id)) {
      const zip = el('button', 'Скачать ZIP · ' + current.templates[id])
      zip.onclick = () => run(zip, () => download('/services/' + encodeURIComponent(id) + '/archive', id + '-' + current.templates[id] + '.zip'))
      controls.append(zip)
    }
    if (canRemoveService(current, id)) {
      const remove = el('button', 'Отменить регистрацию', 'danger')
      remove.onclick = () => run(remove, async () => {
        const zip = Object.hasOwn(current.templates, id) ? ' Скачать ZIP больше не получится.' : ''
        if (!confirm('Отменить регистрацию «' + id + '»? Карточка будет удалена.' + zip + ' Внешний репозиторий сохранится.')) return
        await api.removeService(id, current.revision)
        directory.classList.remove('inspecting')
        await refresh()
      })
      controls.append(remove)
    }
    if (controls.childElementCount) details.append(controls)
    const work = serviceWork(current,id)
    if (work.length) {
      details.append(el('h3', 'В работе'))
      for (const i of work) {
        const button = el('button', '#' + i.id + ' ' + i.title, 'quiet')
        button.onclick = () => ctx.openItem(i)
        details.append(button)
      }
    }
    details.append(el('h3', 'Качество описания'))
    const issues = gaps.get(id)
    if (issues) {
      const list = el('ul')
      for (const issue of issues) {
        const item = el('li', rules[issue.rule] ?? issue.rule)
        if (issue.contract) item.append(' · ', el('code', issue.contract))
        item.append(suggestWork(ctx, issue))
        list.append(item)
      }
      details.append(list)
    } else {
      details.append(el('span', 'Без пробелов', 'good'))
    }
    const { links, contracts } = current.catalog
    const uses = new Set(links.filter(l => l.consumer === id).map(l => l.contract))
    const related = contracts.filter(k => k.provider === id || uses.has(k.id))
    details.append(el('h3', 'Контракты'))
    if (!related.length) details.append(el('small', 'Нет записей о контрактах.'))
    for (const k of related) {
      const item = el('div', '', 'contract')
      const role = k.provider === id ? 'Поставщик' : 'Потребитель'
      const protocol = { http: 'HTTP', grpc: 'gRPC', event: 'Событие', external: 'Внешняя система' }[k.kind]
      item.append(el('strong', k.name), el('small', [protocol, role, k.schema].filter(Boolean).join(' · ')))
      item.append(link('Определение', k.source))
      details.append(item)
    }
  }

  function inspect(service) {
    showService(service)
    for (const row of $('list').children) {
      if (row.dataset.id === service.id) row.setAttribute('aria-current', 'true')
      else row.removeAttribute('aria-current')
    }
    directory.classList.add('inspecting')
    details.scrollTop = 0
    if (matchMedia('(max-width: 1100px)').matches) {
      details.firstChild.focus()
      details.scrollIntoView({ block: 'start' })
    }
  }

  function listServices() {
    const services = current.catalog.services
    const matches = filterServices(services, $('query').value, $('owner').value, $('stage').value)
    const service = matches.includes(selected) ? selected : matches[0]
    $('total').textContent = matches.length === services.length ? services.length : matches.length + ' / ' + services.length
    $('empty').textContent = matches.length ? '' : services.length ? 'Совпадений нет. Измените запрос или фильтры.' : 'Сервисов пока нет.'
    const rows = document.createDocumentFragment()
    for (const s of matches) {
      const row = el('button', '', 'line')
      row.dataset.id = s.id
      if (s === service) row.setAttribute('aria-current', 'true')
      const title = el('span', s.name)
      title.append(el('code', s.id))
      const owner = el('span', s.owner)
      owner.append(el('small', stages[s.lifecycle] ?? 'Без стадии'))
      const n = gaps.get(s.id)?.length
      row.append(title, owner, el('span', n ? 'Пробелы · ' + n : 'Без пробелов', n ? 'gap' : 'good'))
      row.onclick = () => inspect(s)
      rows.append(row)
    }
    $('list').replaceChildren(rows)
    showService(service)
  }

  function render(snapshot, created) {
    current = snapshot
    const { catalog, user, quality, source, revision } = current
    const admin = user.role === 'admin'
    $('project').textContent = catalog.project.name
    $('version').textContent = ({ demo: 'Демо', git: 'Git', new: 'Команда' }[source] || 'Каталог') + ' · ревизия ' + revision
    $('version').title = current.version
    $('user').textContent = user.name
    $('role').textContent = roles[user.role]
    root.querySelectorAll('[data-admin]').forEach(node => { node.hidden = !admin })
    $('sync').hidden = !admin || source !== 'git'
    $('add').hidden = !canEditService(current)
    $('export').disabled = !canExportCatalog(catalog)
    if (!admin) {
      $('members').replaceChildren()
      $('entries').replaceChildren()
    }
    gaps = new Map()
    for (const q of quality) {
      if (!gaps.has(q.service)) gaps.set(q.service, [])
      gaps.get(q.service).push(q)
    }
    const owner = $('owner')
    const previous = owner.value
    owner.replaceChildren(new Option('Все команды', ''))
    const teams = new Set(catalog.services.map(s => s.owner))
    for (const team of [...teams].sort((a,b) => a.localeCompare(b, 'ru'))) owner.add(new Option(team, team))
    if (created) {
      $('query').value = $('stage').value = ''
    } else if (teams.has(previous)) owner.value = previous
    const wanted = created ?? selected?.id
    selected = catalog.services.find(s => s.id === wanted)
    listServices()
    if (!admin && ['access','audit'].includes(page)) go('overview')
    else paint()
    if (created && selected) inspect(selected)
  }

  const refresh = async id => render(await api.request('/catalog'), id)
  $('logout').onclick = () => leave()
  $('refresh').onclick = e => run(e.currentTarget, () => refresh())
  $('update').onclick = e => run(e.currentTarget, async () => {
    await refresh()
    if (page === 'access') await members()
    if (page === 'audit') await audit()
  })
  $('export').onclick = e => run(e.currentTarget, () => download('/export', 'catalog.yaml'))
  $('sync').onclick = e => run(e.currentTarget, async () => {
    if (!confirm('Перечитать каталог из Git?')) return
    await api.request('/sync', 'POST', {})
    await refresh()
  })
  $('stage').add(new Option('Все стадии', ''))
  options($('stage'), stages)
  for (const id of ['query', 'owner', 'stage']) $(id).oninput = listServices
  document.addEventListener('keydown', e => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k' && !$('services').hidden && !root.querySelector('dialog[open]')) {
      e.preventDefault()
      directory.classList.remove('inspecting')
      $('query').focus()
      $('query').select()
    }
  }, { signal: api.signal })

  options(form.elements.lifecycle, stages)
  $('add').onclick = () => openService()
  function openService(service) {
    if (pending) return
    editing = service
    form.reset()
    $('import').reset()
    modal.querySelectorAll('details').forEach(item => { item.open = false })
    modal.querySelector('[data-admin]').hidden = !!editing || current.user.role !== 'admin'
    $('create-title').textContent = editing ? 'Карточка сервиса' : 'Новый сервис'
    form.querySelector('button').textContent = editing ? 'Сохранить изменения' : 'Создать сервис'
    form.elements.namedItem('id').readOnly = !!editing
    form.elements.template.disabled = !!editing
    if (editing) {
      const values = { ...service, aliases: service.aliases.join(', '), template: current.templates[service.id] || '' }
      for (const input of form.elements) {
        if (input.name) input.value = values[input.name] ?? ''
      }
    }
    $('preview').textContent = $('create-error').textContent = ''
    modal.showModal()
  }
  modal.oncancel = e => { if (pending) e.preventDefault() }
  modal.querySelector('.close').onclick = () => { if (!pending) modal.close() }
  $('import').onsubmit = e => {
    e.preventDefault()
    const fields = data(e.currentTarget)
    run(e.submitter, async () => {
      const info = await api.request('/integrations/preview', 'POST', fields)
      const inputs = form.elements
      const slug = info.name.toLowerCase().replace(/[^a-z0-9-]+/g, '-').replace(/^[^a-z]+/, '').slice(0,63).replace(/-+$/, '')
      inputs.namedItem('id').value = slug
      inputs.namedItem('name').value = info.name
      inputs.repo.value = info.repo
      inputs.purpose.value = info.purpose
      $('preview').textContent = [info.language, info.default_branch, 'Проверьте данные перед созданием.'].filter(Boolean).join(' · ')
    })
  }
  form.onsubmit = e => {
    e.preventDefault()
    const values = data(form)
    if (editing) values.template = form.elements.template.value
    const payload = servicePayload(values, current.revision)
    run(e.submitter, async () => {
      const saved = editing
        ? await api.request('/services/' + encodeURIComponent(editing.id), 'PUT', payload)
        : await api.request('/services', 'POST', payload)
      modal.close()
      await refresh(saved.id)
    })
  }

  const issued = $('issued')
  const invite = $('invite')
  options(invite.elements.role, roles)
  issued.querySelector('.close').onclick = () => issued.close()
  issued.onclose = () => {
    $('issued-key').value = ''
    $('copy-status').textContent = ''
  }
  $('copy').onclick = async () => {
    const key = $('issued-key')
    const status = $('copy-status')
    try {
      await navigator.clipboard.writeText(key.value)
      status.textContent = 'Токен скопирован.'
    } catch {
      key.select()
      status.textContent = 'Скопируйте выделенный токен вручную.'
    }
  }
  invite.onsubmit = e => {
    e.preventDefault()
    run(e.submitter, async () => {
      const account = await api.request('/users', 'POST', data(invite))
      invite.reset()
      $('token-hint').textContent = 'Передайте токен пользователю ' + account.name + ' по защищённому каналу. После закрытия окна токен больше не появится.'
      $('issued-key').value = account.token
      issued.showModal()
      await members()
    })
  }
  async function members() {
    const users = await api.request('/users')
    const list = $('members')
    list.replaceChildren()
    for (const user of users) {
      const { name, role } = user
      const me = name === current.user.name
      const row = el('div', '', 'member')
      row.append(el('strong', me ? name + ' (вы)' : name))
      if (me || name === 'admin') row.append(el('span', roles[role]))
      else {
        const select = el('select')
        select.setAttribute('aria-label', 'Роль пользователя ' + name)
        options(select, roles)
        select.value = role
        select.onchange = () => {
          const next = select.value
          select.value = role
          if (!pending && confirm('Изменить роль пользователя ' + name + ' на «' + roles[next] + '»?')) {
            run(select, async () => {
              await api.changeRole(user, next)
              await members()
            })
          }
        }
        const revoke = el('button', 'Отозвать доступ', 'danger')
        revoke.onclick = () => run(revoke, async () => {
          if (!confirm('Отозвать доступ пользователя ' + name + '? Токен перестанет действовать.')) return
          await api.revokeAccess(user)
          await members()
        })
        row.append(select, revoke)
      }
      list.append(row)
    }
  }

  async function audit() {
    const events = await api.request('/audit')
    const entries = $('entries')
    entries.replaceChildren()
    if (!events.length) entries.append(el('p', 'Событий пока нет.'))
    for (const event of events) {
      const row = el('div', '', 'entry')
      const at = new Date(event.at).toLocaleString('ru-RU')
      row.append(el('small', at), el('strong', event.actor), el('span', actions[event.action] ?? event.action), el('code', event.role ? event.target + ' → ' + roles[event.role] : event.target))
      entries.append(row)
    }
  }
  $('reload-audit').onclick = e => run(e.currentTarget, audit)
  function paint() {
    if (['tasks', 'debt', 'migrations'].includes(page)) renderWork(ctx, page, $(page))
    else if (page === 'releases') renderReleases(ctx, $(page))
    else if (!['services', 'access', 'audit'].includes(page)) renderProject(ctx, page, $(page))
    $('menu').textContent = tabsByPage.get(page).textContent + ' ▾'
  }
  const tabsByPage = new Map(Array.from(tabs, tab => [tab.dataset.page, tab]))
  function go(next) {
    const tab = tabsByPage.get(next)
    if (!tab || tab.hidden) return
    $(page).hidden = true
    tabsByPage.get(page).removeAttribute('aria-current')
    page = next
    $(page).hidden = false
    tab.setAttribute('aria-current', 'page')
    $('menu').setAttribute('aria-expanded', 'false')
    if (page === 'services') directory.classList.remove('inspecting')
    paint()
    window.scrollTo(0, 0)
    $(page).querySelector('h1')?.setAttribute('tabindex','-1')
    $(page).querySelector('h1')?.focus({preventScroll:true})
  }
  $('menu').onclick = () => $('menu').setAttribute('aria-expanded', $('menu').getAttribute('aria-expanded') !== 'true')
  for (const tab of tabs) {
    tab.onclick = () => run(tab, async () => {
      if (tab.dataset.page === 'access') await members()
      if (tab.dataset.page === 'audit') await audit()
      go(tab.dataset.page)
    })
  }
  render(initial)
}

if (typeof document !== 'undefined') {
  const login = $('login')
  const key = $('key')
  const submit = login.querySelector('button')
  submit.disabled = false
  login.onsubmit = async event => {
    event.preventDefault()
    if (submit.disabled || !key.value.trim()) return
    submit.disabled = true
    $('login-error').textContent = ''
    const api = session(key.value.trim(), () => leave('Токен недействителен. Войдите снова.'))
    key.value = ''
    function leave(reason = '') {
      api.close()
      $('portal')?.remove()
      $('entry').hidden = false
      $('login-error').textContent = reason
      key.value = ''
      key.focus()
    }
    window.addEventListener('pagehide', () => leave(), { signal: api.signal })
    try {
      const initial = await api.request('/catalog')
      $('entry').hidden = true
      document.body.append($('workspace').content.cloneNode(true))
      dashboard(api, initial, leave)
      $('update').focus({preventScroll:true})
    } catch (error) {
      if (!api.signal.aborted) leave(message(error))
    } finally {
      submit.disabled = false
    }
  }
}
