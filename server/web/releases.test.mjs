import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readiness, releaseTask } from './releases.js'

test('готовность требует подтверждения пробелов и завершения назначенной на релиз работы', () => {
  const release = {
    id: 8, contracts: ['cancel'], services: [{ id: 'api', team: 'A' }, { id: 'web', team: 'B' }],
    checks: [{ kind: 'qa', actor: 'qa' }, { kind: 'unknown', actor: '' }, { kind: 'risk', actor: '' }]
  }
  const snapshot = { work: { items: [
    { id: 1, kind: 'debt', contract: 'cancel', status: 'doing' },
    { id: 2, kind: 'task', service: 'web', status: 'open', release: 8 },
    { id: 3, kind: 'task', service: 'other', status: 'open' },
    { id: 4, kind: 'task', service: 'api', status: 'done' },
    { id: 5, kind: 'debt', release: 9, service: 'api', status: 'open' }
  ] } }
  const first = readiness(release, snapshot)
  assert.equal(first.ready, false)
  assert.equal(first.pending, 2)
  assert.equal(first.risks, 1)
  assert.equal(first.unknown, 1)
  assert.deepEqual(first.tasks.map(item => item.id), [2])
  assert.deepEqual(first.debt.map(item => item.id), [1])
  release.checks.forEach(check => { check.actor = 'qa' })
  assert.equal(readiness(release, snapshot).ready, false)
  snapshot.work.items[1].status = 'done'
  assert.equal(readiness(release, snapshot).ready, true)
  release.checks.length = 0
  assert.equal(readiness(release, snapshot).ready, false)
})

test('незнакомое удаление остаётся и риском совместимости, и пробелом', () => {
  const release = { services: [], contracts: [], checks: [{ kind: 'unknown', risk: true }] }
  const status = readiness(release, { work: { items: [] } })
  assert.equal(status.unknown, 1)
  assert.equal(status.risks, 1)
})

test('связанный техдолг и контракты косвенных потребителей видны для справки', () => {
  const release = { id: 2, services: [], contracts: [], checks: [{ contract: 'refund', actor: 'qa', kind: 'qa' }] }
  const work = { items: [
    { id: 1, title: 'Временная поддержка', kind: 'debt', status: 'open' },
    { id: 2, contract: 'refund', kind: 'task', status: 'open', debt: 1 }
  ] }
  const status = readiness(release, { work })
  assert.equal(status.ready, true)
  assert.deepEqual(status.tasks, [work.items[1]])
  assert.deepEqual(status.debt, [work.items[0]])
})

test('поручение QA переносит исполнителя-команду и сценарий, не создавая устаревшие связи', () => {
  const step = { kind: 'qa', title: 'Платежи', description: 'Один возврат', service: 'pay', consumer: 'pay',
    team: 'Финансы', contract: 'refund', test: 'https://example.org/refund' }
  const release = { id: 2, title: 'R2', due: '2027-01-11', checks: [step] }
  const catalog = { services: [{ id: 'pay' }], contracts: [{ id: 'refund' }], links: [{ contract: 'refund', consumer: 'pay' }] }
  const task = releaseTask(release, 0, catalog)
  assert.equal(task.kind, 'task')
  assert.equal(task.release, 2)
  assert.equal(task.contract, 'refund')
  assert.equal(task.consumer, 'pay')
  assert.equal(task.team, 'Финансы')
  assert.equal(task.due, release.due)
  assert.match(task.description, /Один возврат/)
  assert.match(task.description, /https:\/\/example.org\/refund/)
  const detached = releaseTask(release, 0, { services: [], contracts: [], links: [] })
  assert.equal(detached.consumer, '')
  assert.equal(detached.contract, '')
  assert.equal(detached.service, '')
  assert.match(detached.description, /refund/)
})
