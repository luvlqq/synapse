import { test } from 'node:test'
import assert from 'node:assert/strict'
import { filterItems, consumerCount, itemPayload } from './work.js'

const items = [
  { id: 1, title: 'Проверить отказ', kind: 'task', team: 'Edge', assignee: 'admin', status: 'open', contract: 'authorize', consumer: 'console' },
  { id: 2, title: 'Обновить клиент', kind: 'task', team: 'Edge', assignee: 'alex', status: 'done', description: 'Переход на v2' },
  { id: 3, title: 'Авторизация', kind: 'debt', team: 'Core', assignee: 'admin', status: 'open', service: 'auth' }
]

test('поиск по задачам учитывает команду, статус и исполнителя', () => {
  for (const query of [' ОТКАЗ ', 'authorize', 'Console', '#1']) {
    assert.deepEqual(filterItems(items, 'task', { team: 'Edge', status: 'open', assignee: 'admin', query }), [items[0]])
  }
  assert.deepEqual(filterItems(items, 'task', { query: 'переход' }), [items[1]])
  assert.deepEqual(filterItems(items, 'debt', { assignee: 'admin' }), [items[2]])
  assert.deepEqual(filterItems(items, 'task', { team: 'Core' }), [])
})

test('переход с обзора показывает все незавершённые работы выбранной команды', () => {
  const rows = ['open', 'doing', 'review', 'done'].map(status => ({ ...items[0], status }))
  assert.deepEqual(filterItems(rows, 'task', { team: 'Edge', status: 'active' }), rows.slice(0, 3))
  assert.deepEqual(filterItems(items, 'debt', { team: 'Core', status: 'active' }), [items[2]])
  assert.deepEqual(filterItems(items, 'task', { team: 'Core', status: 'active' }), [])
})

test('оценка риска учитывает уникальных прямых потребителей сервиса, контракта или отдельную связь', () => {
  const catalog = {
    contracts: [{ id: 'list', provider: 'registry' }, { id: 'get', provider: 'registry' }, { id: 'find', provider: 'search' }],
    links: [
      { contract: 'list', consumer: 'web' }, { contract: 'get', consumer: 'web' },
      { contract: 'get', consumer: 'mobile' }, { contract: 'find', consumer: 'api' }
    ]
  }
  assert.equal(consumerCount(catalog, { service: 'registry' }), 2)
  assert.equal(consumerCount(catalog, { service: 'registry', contract: 'list' }), 1)
  assert.equal(consumerCount(catalog, { contract: 'get', consumer: 'web' }), 1)
  assert.equal(consumerCount(catalog, { contract: 'get', consumer: 'removed' }), 0)
  assert.equal(consumerCount(catalog, {}), 0)
})

test('форма сохраняет числовые ссылки и позволяет убрать привязку', () => {
  const values = { title: '  Проверить  ', release: '2', debt: '3', status: 'doing' }
  assert.deepEqual(itemPayload('task', values), { title: 'Проверить', kind: 'task', release: 2, debt: 3, status: 'doing' })
  assert.deepEqual(itemPayload('debt', { title: 'Риск', release: '' }), { title: 'Риск', kind: 'debt', release: null, debt: null })
})
