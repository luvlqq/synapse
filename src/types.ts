export type Selection = { type: "service" | "contract"; id: string; consumer?: string }
export type Service = {
  id: string
  name: string
  purpose: string
  owner: string
  repo: string
  aliases: string[]
}
export const protocolName = { event: "Событие", http: "HTTP", grpc: "gRPC", external: "Внешняя" }
export type Contract = {
  id: string
  name: string
  kind: keyof typeof protocolName
  provider: string
  source: string
  schema: string | null
  aliases: string[]
}
export type Link = { contract: string; consumer: string; source: string; verified: string }
export type Check = {
  contract: string
  consumer: string
  given: string
  action: string
  expected: string
  test: string | null
}
export type Decision = {
  id: string
  title: string
  objects: string[]
  reason: string
  decision: string
  author: string
  date: string
  status: "принято" | "предложено" | "заменено"
  source: string
  replacement: string | null
}
export type Catalog = {
  project: { id: string; name: string; format: number }
  services: Service[]
  contracts: Contract[]
  links: Link[]
  decisions: Decision[]
  checks: Check[]
}
export type Snapshot = { catalog: Catalog; version: string; date: string; warnings: string[]; draft: boolean }
export type Hit = { kind: "service" | "contract" | "decision"; id: string; name: string; source: string }
export type Affected = {
  service: Service
  routes: { path: string[]; reason: string; link: Link; checks: Check[]; gaps: string[] }[]
}
export type Impact = { contract: Contract; direct: Affected[]; indirect: Affected[]; gaps: string[] }
