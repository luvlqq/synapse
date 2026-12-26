import { test, beforeEach } from "node:test"
import assert from "node:assert/strict"
import {
  readProjects,
  rememberCatalog,
  rememberAnalysis,
  changeProject,
  historyTemporary,
} from "../src/history.ts"

let stored
beforeEach(() => {
  stored = null
  globalThis.localStorage = {
    getItem: () => stored,
    setItem: (_, value) => {
      stored = value
    },
  }
})

test("reopening a catalog refreshes name and recency, keeping the star and other branches", () => {
  rememberCatalog("/a", "main", "First")
  changeProject(readProjects()[0], "star")
  rememberCatalog("/a", "stable", "Other")
  rememberAnalysis("/a")
  rememberCatalog("/a", "main", "Renamed")
  const rows = readProjects()
  assert.deepEqual(
    rows.map((p) => [p.name, p.branch, p.starred]),
    [
      ["Renamed", "main", true],
      ["a", null, false],
      ["Other", "stable", false],
    ],
  )
  assert.ok(rows.every((p) => Number.isSafeInteger(p.opened)))
  changeProject(rows[0], "star")
  assert.equal(readProjects()[0].starred, false)
  changeProject(rows[1], "forget")
  assert.deepEqual(
    readProjects().map((p) => p.branch),
    ["main", "stable"],
  )
})

test("a star survives the limit of 15 recent folders", () => {
  rememberAnalysis("/pinned")
  changeProject(readProjects()[0], "star")
  for (let i = 0; i < 20; i++) rememberAnalysis("/projects/repo" + i)
  const rows = readProjects()
  assert.equal(rows.length, 16)
  assert.ok(rows.some((p) => p.name === "pinned" && p.starred))
  assert.equal(rows.filter((p) => !p.starred)[0].name, "repo19")
  rememberAnalysis("/pinned")
  assert.equal(readProjects().length, 16)
})

test("invalid persisted entries do not become clickable roots", () => {
  stored = "{"
  assert.deepEqual(readProjects(), [])
  rememberCatalog("/ok", "main", "Valid")
  const row = readProjects()[0]
  stored = JSON.stringify([
    null,
    {},
    row,
    { ...row, root: "../escape" },
    { ...row, root: "/path/../escape" },
    { ...row, root: "//remote/share" },
    { ...row, root: "https://site" },
    { ...row, branch: 3 },
    { ...row, opened: -1 },
    { ...row, starred: "no" },
    { ...row, name: "" },
  ])
  assert.deepEqual(readProjects(), [row])
})

test("an unavailable storage does not prevent opening projects", () => {
  globalThis.localStorage = {
    getItem() {
      throw Error("denied")
    },
    setItem() {
      throw Error("denied")
    },
  }
  rememberAnalysis("/demo/app")
  assert.equal(readProjects()[0].name, "app")
  assert.equal(historyTemporary(), true)
})
