# Synapse desktop guide

[Русский](guide.ru.md) · **English** · [Project overview](../README.md) · [Team portal guide](../server/README.md)

Use the desktop app to trace a change from a contract to the services that consume it, the teams that own them and the checks QA should run. You can start with an existing catalog, create a new one or discover connections in local source repositories.

[Projects](#open-a-project) · [Discovery](#map-a-codebase) · [QA](#prepare-a-qa-handoff) · [Catalog format](#catalog-format-1) · [CI](#check-a-branch-in-ci) · [MCP](#connect-codex-over-mcp) · [Optional demo](#optional-demo) · [Build](#build-and-test-on-macos)

Download [Synapse 0.6.0](https://github.com/luvlqq/synapse/releases/tag/v0.6.0) for your operating system and CPU, then extract the archive.

- **Desktop on Apple Silicon.** Open `Synapse.app` from the macOS ARM64 bundle. The interface is in Russian. This guide pairs labels with their English meanings. The app works locally without a web server or token.
- **Command-line tools.** On Linux, macOS or Windows, open a terminal in the extracted folder. Use `synapse-check` to validate a Git catalog, `synapse-mcp` to query it from an assistant or `synapse-server` to [launch the portal](../server/README.md#run-from-the-command-line). In PowerShell, use the `.exe` filenames.

## Open a project

| Shortcut | Action |
|---|---|
| **⌘1** | Return to **Проекты** (Projects) to switch projects. |
| **⌘O** | Open the root of a local Git clone containing `catalog.yaml`. |
| **⌘N** | Create a catalog in a new directory. |
| **⇧⌘O** | Analyze a folder of source repositories. |
| **⌘K** | Search the current catalog or code map. |

### Start with an existing catalog

Choose **Открыть каталог** (Open catalog), select the clone, and enter the name of the **local** branch, such as `main`. Confirm that the displayed commit matches the one you want to inspect.

| View | Data source | What it is for |
|---|---|---|
| **Общий снимок** (Shared snapshot) | Latest commit on the selected local branch | Reviewed dependencies, QA reports, and comparison with MCP results |
| **Черновик** (Draft) | Files in the working directory, including uncommitted changes | Previewing edits before review |
| **Анализ кода** (Code analysis) | Committed files in selected service repositories | Discovering candidate contracts and links |

Synapse reads refs already available locally. Update your branch with your Git client, then click **Перечитать каталог** (Reload catalog). If a refresh fails, the open window keeps its last valid snapshot and shows a warning. A first load with no valid snapshot can only show diagnostics. Check the commit before sharing a report.

### Start with a blank catalog

1. Choose **Новый каталог** (New catalog) and give the new directory a name. Fill in the project and its first service. If the repository has no web URL yet, use a reference such as `repo://search-api`.
2. Click **Применить** (Apply), then **Проверить catalog.yaml** (Review catalog.yaml). Check the destination and generated YAML.
3. Click **Сохранить черновик** (Save draft). Synapse creates a local Git repository on `main` and writes the working file. An existing directory cannot be used for a new project.
4. Review the files and commit them using your team's Git workflow. The first commit makes the shared snapshot, branch checks, and MCP available.

To explore the map in the README, commit the [sample catalog](example/catalog.yaml) as `catalog.yaml` at the root of a separate Git repository. The links use `example.org` as a placeholder. The sample leaves eight quality issues for you to investigate.

### Find an owner or a dependency

In **Сервисы** (Services), combine team, system, and lifecycle filters. Click an active filter again to remove it. In **Контракты** (Contracts), team and system filters refer to the provider. **Карта** (Map) keeps your selection when you switch from the list.

Catalog search covers the whole visible snapshot, including entries outside the current filters. Search by ID, name, alias, owner, purpose, system, lifecycle, or text in an accepted decision. Enter opens the first result. Clear the query to restore the filtered list.

The app remembers up to 15 recent projects. A star pins a favorite. Removing a history entry leaves the files intact. If you open a catalog and a source folder together, the app remembers that pairing for the catalog path and branch. Reopening it rescans the sources when available. History lives in `~/Library/Application Support/dev.synapse.catalog/projects.json`.

## Map a codebase

Open **Анализ кода** (Code analysis) and select the parent folder of your team's local clones. You can keep the catalog open in the **Каталог** tab. Switching tabs leaves the working files unchanged.

**Check the source first.** For each repository, the scanner tries `origin/main`, `main`, `origin/master`, `master`, and `HEAD` in order, stopping at the first available local ref. Inspect the branch and commit displayed for each service. Uncommitted edits stay out of the scan.

**Follow an arrow.** One arrow groups contracts of the same kind between two components. Select it to inspect definitions and call sites. HTTP and gRPC arrows point from client to server. Event arrows point from publisher to subscriber. Dashed arrows point from clients to possible external dependencies.

**Verify the match.** The scanner looks for evidence such as a Protobuf RPC, a Go server registration, and a typed client call. It can also match Go routes with JavaScript or TypeScript `fetch` and `apiFetch` calls, and Kafka producers with consumers using explicit topic names. It recognizes OpenAPI, Swagger, GraphQL, and selected Go patterns for SQL, Redis, Cron, and Asynq. Repository code never runs during analysis.

- **Пробелы** (Gaps) lists definitions without known clients and calls without a clear provider. Calls in tests are hints. They do not create map edges.
- **Внешние** (External systems) shows candidates inferred from SDK calls and HTTP client patterns. Confirm the actual database, broker, or endpoint. Two clients using the same product may use different instances.
- **Пересканировать** (Rescan) preserves the current repository selection. Search filters the map and detail pane. The repository checkboxes control what goes into a copied prompt.

<details>
<summary>Scan limits and blind spots</summary>

The scanner searches the selected directory and three levels below it. Each ordinary clone counts as one service. It skips nested clones inside a discovered repository, linked worktrees with a `.git` file, symlinks, common build paths, and files over 512 KiB.

A run covers up to 32 repositories, 3,000 directories during discovery, 5,000 eligible files per repository, and 64 MiB of source in total. Generated `*_grpc.pb.go` files contribute method constants only. Dynamic names, interface dispatch, wrappers, and ambiguous providers can hide real dependencies.

</details>

### Turn confirmed findings into a draft

1. Keep the relevant repositories selected. Choose **Сравнить с каталогом** (Compare with catalog) or **Создать каталог…** (Create catalog). The editor reads the working copy, including existing edits.
2. Search by method, route, or service. Select only findings you can confirm. **Выбрать новые** (Select new) affects visible results. Links that disappeared from a scan remain available for manual review.
3. Click **Собрать черновик** (Build draft). Selected repositories become services. Accepting a new link includes its contract. Updating the source of an existing contract requires a separate confirmation.
4. Select a service, contract, link, or QA check, fill in missing fields, and click **Применить**. For manual edits, use **Редактор → Редактировать рабочую копию** (Editor → Edit working copy).
5. Preview the YAML and save the draft. Inspect the diff, submit it for review, and update the local branch after merge. Return to **Общий снимок** to verify the result.

> Saving rewrites `catalog.yaml` and drops comments and original formatting. Existing decision files stay in place. If the YAML changed after the editor read it, compare again against the current copy.

### Work with a coding assistant

**Промпт** (Prompt) prepares text containing selected repository names, relative file paths, commits, and candidate links. Review it before sharing it with an approved assistant. Synapse leaves model invocation to you. Review any proposed YAML before saving it.

**Правила** (Rules) previews a block for `AGENTS.md` or `CLAUDE.md`. Confirm the repository and exact path before appending it. If Claude already imports `@AGENTS.md`, updating that file is enough. Synapse refuses duplicate installations, symlinks, and files larger than 256 KiB. To undo the change, remove only the inserted block marked `<!-- synapse:contracts -->` and inspect the diff.

## Prepare a QA handoff

In **Изменения** (Changes), choose a scanned repository and enter two local revisions. The default comparison uses `HEAD~1` and `HEAD`. You can also use branches, tags, commit hashes, or an already fetched ref such as `refs/merge-requests/12/head`. For changes since a branch diverged, supply the base commit explicitly.

Click **Сравнить** (Compare). Synapse compares the two committed trees directly, leaving your checkout untouched. It checks Protobuf RPCs and fields, Go routes and topics, OpenAPI, Swagger, GraphQL, AsyncAPI, Avro, and JSON Schema. Review removals, signature changes, field numbers, types, and required fields with the actual clients in mind.

The Markdown handoff lists commits, files, potential risks, and QA tasks. With a shared catalog open, matched contracts gain owner and consumer details, evidence, and recorded checks. A code-only report flags unknown consumers. Catalog drafts stay out of the report.

Direct impact comes from recorded links. Indirect impact follows a second contract from a direct consumer and shows possible two-hop paths. Treat these paths as leads for investigation. Missing links can also mean incomplete coverage.

A comparison covers at most 128 eligible files, 1 MiB per read, and 65,536 field and RPC pairs per schema. Review skipped files, cross-file references, and dynamic names separately.

### Close quality gaps

| Rule | What to verify |
|---|---|
| `missing_owner` | Replace the imported placeholder `Не указан` with the responsible team. |
| `local_repo` | Replace a local `repo://` reference with a shared repository URL. |
| `missing_docs` | Add a documentation link. |
| `missing_runbook` | Add an on-call runbook for a production service. |
| `missing_schema` | Record the contract's schema version. |
| `no_consumers` | Look for a confirmed consumer and its call site. |
| `missing_qa` | Add a scenario for the contract and consumer. |
| `missing_test` | Add an automated test link to each scenario that lacks one. |

Contract issues belong to the provider. QA issues belong to the consumer. Coverage counts documentation by service, versions by contract, and checks by unique contract–consumer pair. A pair has automated test coverage only when every recorded scenario has a test link. Synapse checks the records without running tests or opening URLs.

Choose **Исправить** (Fix) on an issue in a working project and review the proposed IDs. Leave unknown consumers unresolved until you have evidence. Save, check **Качество** on the draft, and repeat the check on the shared snapshot after merge.

## Catalog format 1

Store a UTF-8 `catalog.yaml` at the root of the catalog repository. A minimal valid catalog can begin with a single service.

```yaml
project:
  id: platform
  name: Platform
  format: 1
services:
  - id: search-api
    name: Search API
    purpose: Searches indexed documents by keyword.
    owner: Discovery
    repo: repo://search-api
    lifecycle: experimental
contracts: []
links: []
checks: []
```

This example passes structural validation and deliberately leaves quality gaps for the repository and documentation. See [the full example](example/catalog.yaml) for connected records.

| Record | Fields and constraints |
|---|---|
| `services` | Each service needs `id`, `name`, `purpose`, `owner`, and `repo`. Optional fields include `aliases`, `system`, `lifecycle`, `docs`, and `runbook`. |
| `contracts` | Give each contract an `id`, `name`, `kind`, `provider` service ID, and `source`. Optional fields include `aliases` and a string `schema` version. |
| `links` | One entry per `contract` and `consumer` pair, with a `source` and a `verified` date. |
| `checks` | Any number of scenarios per existing pair. Include `contract`, `consumer`, `given`, `action`, and `expected`. Omit `test` until you have an automated test URL. |

- Choose `experimental`, `production`, or `deprecated` for `lifecycle`. Contract kinds are `http`, `grpc`, `event`, and `external`. For an external dependency, record the external system as the provider and link its client as the consumer.
- Service, contract, and decision IDs share a namespace. Use up to 128 ASCII letters, digits, hyphens, underscores, or periods. A period cannot be the first character. The portal uses [stricter rules](../server/README.md#run-from-the-command-line) for newly registered IDs.
- Use `YYYY-MM-DD` dates and HTTP(S) URLs without credentials. The fields `services.repo`, `contracts.source`, and `links.source` also accept references such as `repo://api` or `repo://api/src/server.go#L8`. Clicking one copies the reference.
- Versions 0.5 and 0.6 open older catalogs without migration. Update desktop and MCP clients before introducing the optional service fields added in 0.5. Version 0.4 rejects unknown fields.

### Record a decision

On a working branch, open **Решения → Добавить решение** (Decisions → Add decision), review the Markdown, and save it. Synapse creates `decisions/<id>.md` without overwriting existing files.

Use the [sample decision](../demo/decisions/compat.md) for the YAML header. Match the filename to `id` and reference existing services or contracts in `objects`. Keep the literal headings `## Причина` (Reason) and `## Решение` (Decision). The parser expects the Russian status values `предложено` (proposed), `принято` (accepted), and `заменено` (superseded). For a superseded decision, set `replacement` to the new decision's ID. The app shows history. MCP returns accepted decisions only.

> Keep credentials, environment values, customer data, raw logs, private conversations, and absolute local paths out of catalog files. Review the content before sharing it. Structural validation cannot identify every sensitive value.

## Check a branch in CI

Run the following command from the extracted archive or, for a source build, from `target/release`. Replace the clone path and local branch. The checker needs Git. In PowerShell use `.\synapse-check.exe` and a Windows path.

```sh
./synapse-check /absolute/path/to/catalog main
```

The checker reads the tip of a named **local branch** without checking it out or contacting a remote. In CI, make sure that branch points to the exact commit under review. A detached checkout alone does not establish that branch. Uncommitted changes stay out of the report.

| Exit code | Meaning | Next step |
|---|---|---|
| `0` | Valid catalog, no quality issues | Record the checked commit. |
| `1` | Valid catalog with quality gaps | Inspect `issues` and apply the team's quality policy. |
| `2` | Argument, repository, format, or I/O error | Check the clone, branch, and catalog in the desktop app, then rerun. |

Codes 0 and 1 both print JSON to stdout containing `project_id`, `version` (commit hash), and `issues`. Preserve the report even when the quality check exits with 1.

## Connect Codex over MCP

The local `synapse-mcp` process uses stdio. Each process reads one catalog selected at startup. The tools cannot switch projects, accept filesystem paths, or modify the catalog. Only connect a catalog to a profile approved for that data. Model providers may receive the context returned by tools.

From the extracted archive or `target/release`, register your project's catalog with Codex. Replace the absolute path, local branch and `project.id` with the values for your project. In PowerShell use `"$PWD\synapse-mcp.exe"` and the path to your clone.

```sh
codex mcp add synapse-platform -- "$PWD/synapse-mcp" "/absolute/path/to/catalog" main platform
```

To explore the tools without connecting a private catalog, register the built-in Prometheus example.

```sh
codex mcp add synapse-pilot -- "$PWD/synapse-mcp" --pilot
```

Registration changes your Codex configuration. Use `codex mcp remove synapse-pilot` to remove the example or `codex mcp remove synapse-platform` to remove the project connection.

| Tool | Try it with `--pilot` | What to look for |
|---|---|---|
| `search_context` | `{"query":"PromQL"}` | The instant query endpoint and other matches in the catalog |
| `get_service` | `{"service_id":"keda"}` | Owner, contracts, dependencies, decisions and `data.quality` |
| `get_impact` | `{"contract_id":"instant-query"}` | Direct consumers `keda` and `prometheus-adapter`, plus evidence and proposed checks |
| `list_quality` | `{"service_id":"keda"}` | `missing_docs` and `missing_test` in `data.issues` |

Search and quality queries accept a `limit` from 1 to 10, defaulting to 10. For `list_quality`, all arguments are optional. Start at offset 0, pass `data.next_offset` as `offset` until it becomes `null`, and restart paging if `version` changes.

For a linked catalog, MCP checks the local branch on every tool call. A failed refresh can leave the process using its last valid snapshot. Compare `version` with the desktop window and review warnings before relying on the result. Unknown IDs return `isError` with a reason.

## Optional demo

Two read-only examples in **Проекты** (Projects) work without Git or a server and stay out of project history. **Prometheus** traces requests to a public API. The steps below use **Бронирования** (Bookings) to trace an event through two services.

1. Open **Бронирования**, press **⌘K**, type `billing` and press **Enter**. The alias opens **Платежи** (Payments).
2. Select `booking.cancelled` and open **Что проверить** (What to test). Both `payments` and `notifications` subscribe to the event. Payments expects exactly one full refund when both event formats arrive. Notifications has no recorded scenario.
3. Open **Решения** (Decisions). The [compatibility decision](../demo/decisions/compat.md) explains why the payment service must accept both formats while the queue drains.
4. Check **Качество** (Quality). Expect four gaps across three services. The [demo catalog](../demo/catalog.yaml) shows the records behind this result.

![The QA panel shows one refund check and one missing scenario for the booking cancellation event.](screenshots/impact.jpg)

For the same example over MCP, use `--demo` in place of `--pilot`. The [web portal](../server/README.md) also has an editable copy of this example.

## Build and test on macOS

The Apple Silicon build uses Rust 1.100, Git, and the Xcode command line tools. The web tests use Node.js 22.14 or newer. From the project root, run `cargo run -p synapse-desktop` for development or build only the CLI tools with `cargo build --locked --release -p synapse-core --bins`.

For the full local build, run each check in order and resolve failures before packaging.

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
node --experimental-strip-types --test tests/*.test.mjs server/web/*.test.mjs
sh desktop/bundle-macos.sh
```

The script verifies the local ad hoc signature and produces `target/release/gpui/Synapse-0.6.0-macos-arm64.zip` on Apple Silicon. The archive includes the GPUI app, team server, launcher, and both CLI tools. Developer ID signing and Apple notarization are separate distribution steps.
