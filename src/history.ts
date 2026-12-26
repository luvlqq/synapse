export type RecentProject = {
  root: string
  branch: string | null
  name: string
  opened: number
  starred: boolean
}

const key = "synapse.projects.v1"
let temporary: RecentProject[] | undefined

export function historyTemporary() {
  return temporary !== undefined
}

function valid(entry: RecentProject): boolean {
  const text = (value: unknown) => typeof value === "string" && !!value.trim() && !/[\r\n\0]/.test(value)
  return (
    !!entry &&
    text(entry.root) &&
    /^(?:\/|[a-z]:[\\/])/i.test(entry.root) &&
    !entry.root.startsWith("//") &&
    !entry.root.split(/[\\/]/).includes("..") &&
    (entry.branch === null || text(entry.branch)) &&
    text(entry.name) &&
    Number.isSafeInteger(entry.opened) &&
    entry.opened > 0 &&
    entry.opened <= 8640000000000000 &&
    typeof entry.starred === "boolean"
  )
}

export function readProjects(): RecentProject[] {
  if (temporary) return temporary
  try {
    const data = JSON.parse(localStorage.getItem(key) ?? "[]")
    return Array.isArray(data) ? data.filter(valid) : []
  } catch (e) {
    if (!(e instanceof SyntaxError)) temporary = []
    return []
  }
}

function save(entries: RecentProject[]) {
  let recent = 0
  const kept = entries.filter((p) => p.starred || ++recent <= 15)
  if (temporary) temporary = kept
  else {
    try {
      localStorage.setItem(key, JSON.stringify(kept))
    } catch {
      temporary = kept
    }
  }
  return kept
}

function remember(root: string, branch: string | null, name: string) {
  const rows = readProjects()
  const previous = rows.find((p) => p.root === root && p.branch === branch)
  const entry = { root, branch, name, opened: Date.now(), starred: previous?.starred ?? false }
  if (valid(entry)) save([entry, ...rows.filter((p) => p !== previous)])
}

export function rememberCatalog(root: string, branch: string, name: string) {
  remember(root, branch, name)
}

export function rememberAnalysis(root: string) {
  remember(root, null, root.split(/[\\/]/).filter(Boolean).pop() || root)
}

export function changeProject(project: RecentProject, action: "star" | "forget") {
  return save(
    readProjects().flatMap((p) => {
      if (p.root !== project.root || p.branch !== project.branch) return [p]
      return action === "forget" ? [] : [{ ...p, starred: !p.starred }]
    }),
  )
}
