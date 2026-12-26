import { test } from 'node:test'
import { readFileSync } from 'node:fs'
import assert from 'node:assert/strict'
import { filterServices, safeLink, session, servicePayload, canEditService, canRemoveService, canExportCatalog } from './app.js'

const services = [
  { id: 'api', name: 'Платежи', purpose: 'Возврат средств', owner: 'Финансы', aliases: ['billing'], lifecycle: 'production' },
  { id: 'web', name: 'Магазин', owner: 'Клиенты', system: 'Витрина', aliases: [] }
]

test('поиск учитывает регистр, назначение, команду, систему и псевдонимы', () => {
  for (const q of [' BILLING ', 'ПЛАТЕЖИ', 'средств', 'финансы', 'api']) {
    assert.deepEqual(filterServices(services, q, '', ''), [services[0]])
  }
  assert.deepEqual(filterServices(services, 'витрина', '', ''), [services[1]])
  assert.deepEqual(filterServices(services, '', '', ''), services)
  assert.deepEqual(filterServices(services, '', 'Клиенты', 'production'), [])
  assert.deepEqual(filterServices(services, '', 'Финансы', 'production'), [services[0]])
})

test('навигация разрешена только для абсолютных HTTP(S)-ссылок без учётных данных', () => {
  assert.equal(safeLink('https://example.org/stores#start'), 'https://example.org/stores#start')
  assert.equal(safeLink('http://localhost:3000/docs'), 'http://localhost:3000/docs')
  for (const invalid of ['file:///tmp/x', 'javascript:alert(1)', '//other', 'repo://api', '', '/api/users', 'https://admin:x@example.org', undefined]) {
    assert.equal(safeLink(invalid), undefined)
  }
})

test('API передаёт ключ только серверу и завершает сеанс после 401', async t => {
  let expired = 0
  const fetch = t.mock.method(globalThis, 'fetch', async (path, options) => {
    assert.equal(path, '/api/catalog')
    assert.equal(options.headers.Authorization, 'Bearer test')
    assert.equal(options.redirect, 'error')
    return Response.json({ error: 'Auth' }, { status: 401 })
  })
  const api = session('test', () => expired++)
  await assert.rejects(api.request('/catalog'))
  assert.equal(expired, 1)
  await assert.rejects(api.request('/catalog'))
  assert.equal(fetch.mock.callCount(), 1)
})

test('выход отменяет запросы, даже если ответ пришёл позже', async t => {
  let reply
  t.mock.method(globalThis, 'fetch', () => new Promise(resolve => { reply = resolve }))
  const api = session('test', () => assert.fail())
  const pending = api.request('/catalog')
  api.close()
  reply(Response.json({ secret: 'private' }))
  await assert.rejects(pending, { name: 'AbortError' })
})

test('новый сервис сохраняет обязательные поля, псевдонимы, шаблон и номер ревизии', () => {
  const values = { id: 'api', name: 'API', owner: ' Core ', purpose: 'Интеграции', repo: 'repo://api', aliases: ' app, , internal ', system: '', lifecycle: '', docs: '', runbook: '', template: '' }
  assert.deepEqual(servicePayload(values, 0), {
    service: { id: 'api', name: 'API', owner: 'Core', purpose: 'Интеграции', repo: 'repo://api', aliases: ['app','internal'] },
    template: null,
    revision: 0
  })
  const item = servicePayload({ ...values, template: 'node-http', lifecycle: 'experimental' }, 4)
  assert.equal(item.service.lifecycle, 'experimental')
  assert.equal(item.template, 'node-http')
  assert.equal(item.revision, 4)
})

test('изменять можно только разрешённые записи сервера с правами редактора', () => {
  for (const role of ['viewer', 'editor', 'admin']) {
    const snapshot = { user: { role }, editable: ['server'] }
    assert.equal(canEditService(snapshot, 'git'), false)
    assert.equal(canEditService(snapshot, 'server'), role !== 'viewer')
    assert.equal(canEditService(snapshot), role !== 'viewer')
  }
})

test('администратор может отменить только регистрацию, ещё не принятую в Git', () => {
  for (const role of ['viewer', 'editor', 'admin']) {
    const snapshot = { user: { role }, editable: ['server'] }
    assert.equal(canRemoveService(snapshot, 'git'), false)
    assert.equal(canRemoveService(snapshot, 'server'), role === 'admin')
    assert.equal(canRemoveService(snapshot), false)
  }
})

test('пустой каталог нельзя выгрузить', () => {
  assert.equal(canExportCatalog({ services: [] }), false)
  assert.equal(canExportCatalog({ services }), true)
})

test('изменение роли, отзыв доступа и отмена регистрации передают ревизию отображённой записи', async t => {
  const calls = []
  t.mock.method(globalThis, 'fetch', async (path, options) => {
    calls.push([path, options.method, JSON.parse(options.body)])
    return Response.json({ ok: true })
  })
  const api = session('test', () => assert.fail())
  const user = { name: 'team-one', revision: 3, role: 'editor' }
  await api.changeRole(user, 'viewer')
  await api.revokeAccess(user)
  await api.removeService('team-service', 10)
  assert.deepEqual(calls, [
    ['/api/users/team-one', 'PUT', { role: 'viewer', revision: 3 }],
    ['/api/users/team-one', 'DELETE', { revision: 3 }],
    ['/api/services/team-service', 'DELETE', { revision: 10 }]
  ])
})

test('разметка не перекрывает элементы управления и не требует встроенных скриптов или стилей', () => {
  const page = readFileSync(new URL('./index.html', import.meta.url), 'utf8')
  const ids = [...page.matchAll(/\bid="([^"]+)"/g)].map(m => m[1])
  assert.equal(new Set(ids).size, ids.length)
  assert.doesNotMatch(page, /\s(?:on\w+|style)=|<style\b|<script(?![^>]*src=)/i)
})
