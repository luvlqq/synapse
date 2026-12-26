import { test } from "node:test"
import assert from "node:assert/strict"
import { promptFor, previewGraph } from "../src/discovery.ts"

const repos = ["api", "app", "other"].map((name) => ({ name, revision: "abc123", branch: "main", files: 1 }))
const edges = ["Read", "Write"].map((name) => ({
  kind: "grpc",
  name,
  provider: "api",
  consumer: "app",
  definition: "api.proto:3",
  usage: "client.go:7",
}))
test("preview groups related edges but prompt includes individual call sites and only selected repositories", () => {
  const graph = previewGraph(repos, edges)
  assert.equal(graph.contracts.length, 1)
  assert.equal(graph.services.length, 3)
  assert.equal(graph.links[0].consumer, "app")
  const prompt = promptFor(repos.slice(0, 2), edges, "example")
  for (const word of [
    "example",
    "Read",
    "Write",
    "api.proto:3",
    "client.go:7",
    "abc123",
    "catalog.yaml",
    "links",
    "checks",
  ])
    assert.ok(prompt.includes(word), word)
  assert.ok(!prompt.includes("other"))
  assert.match(promptFor(repos, [], null), /Нет совпадений/)
})

test("external services are distinct graph nodes with evidence, selected scope and unpaired methods in prompt", () => {
  const details = {
    external: [
      {
        category: "database",
        name: "PostgreSQL",
        consumer: "app",
        evidence: "postgres.Open",
        usage: "db.go:11",
      },
      {
        category: "database",
        name: "PostgreSQL",
        consumer: "other",
        evidence: "postgres.Open",
        usage: "hidden.go:9",
      },
    ],
    declarations: [
      {
        provider: "api",
        kind: "grpc",
        service: "test.v1.Store",
        name: "Unclaimed",
        definition: "api.proto:8",
        registered: true,
      },
    ],
    unresolved: [
      { consumer: "app", kind: "http", name: "GET /lookup", usage: "client.ts:1", reason: "unknown" },
    ],
  }
  const selected = repos.slice(0, 2)
  const graph = previewGraph(selected, edges, details)
  assert.equal(graph.services.filter((s) => s.name === "PostgreSQL").length, 1)
  assert.equal(graph.contracts.filter((c) => c.kind === "external").length, 1)
  const prompt = promptFor(selected, edges, "example", details)
  for (const word of [
    "Unclaimed",
    "test.v1.Store",
    "GET /lookup",
    "postgres.Open",
    "db.go:11",
    "PostgreSQL",
    "external",
    "Kafka",
  ])
    assert.ok(prompt.includes(word), word)
  assert.ok(!prompt.includes("hidden.go"))
})

test("selection hides excluded endpoints without implying they do not exist", async () => {
  const { scoped } = await import("../src/discovery.ts")
  const scan = {
    repos,
    edges,
    external: [],
    warnings: [],
    declarations: edges.map((e) => ({ ...e, registered: true })),
    unresolved: [],
  }
  const client = scoped(scan, new Set(["app"]))
  const provider = scoped(scan, new Set(["api"]))
  assert.equal(client.unresolved.length, 2)
  const text = promptFor(client.repos, client.edges, null, client)
  assert.ok(text.includes("client.go:7"))
  assert.ok(!text.includes("api.proto:3"))
  assert.ok(promptFor(provider.repos, provider.edges, null, provider).includes("за пределами выборки"))
})
