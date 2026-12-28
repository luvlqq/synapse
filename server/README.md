# Synapse 1.0 team portal

[Русский](README.ru.md) · **English** · [Project overview](../README.md)

Track project tasks, technical debt, releases, incidents and migrations alongside a shared service catalog. Each server hosts one project. The binary includes the web UI and templates. Install Git if you want to connect a catalog repository.

[Project work](#project-work) · [Command line](#run-from-the-command-line) · [Mac launcher](#quick-start-on-macos) · [Services](#create-a-service) · [Access](#manage-access) · [Git](#publish-catalog-changes-through-git) · [Operations](#run-a-shared-instance) · [API](#http-api)

## Get the tools

Extract the 1.0 archive for your system and CPU and open a terminal in the folder containing the binaries. To build from source, see the commands below.

| Tool | Purpose |
|---|---|
| `synapse-server` | Host the catalog and its web interface |
| `synapse-check` | Check a Git catalog locally or in CI |
| `synapse-mcp` | Query a catalog from a compatible coding assistant |

Linux and macOS users can run the commands below directly. The macOS Apple Silicon bundle also includes `Synapse.app` and a [launcher](#quick-start-on-macos). The UI is in Russian. This guide pairs the on-screen labels with their English meanings.

<details>
<summary>Build the three tools from source instead</summary>

Run these commands from the Synapse source root with Rust, Cargo and a C compiler installed.

```sh
cargo build --locked --release -p synapse-server -p synapse-core --bins
cd target/release
```

</details>

## Run from the command line

Run `init` once. Choose a new private data directory outside repositories and shared drives. Its parent must exist. On success, `init` prints the administrator's token **once**. Save it in a password manager and keep it out of logs and chat. To restart the server, repeat only `serve`.

**Linux and macOS**

```sh
./synapse-server init "$HOME/synapse-team" --new platform "Platform"
./synapse-server serve "$HOME/synapse-team" 127.0.0.1:8787
```

**Windows PowerShell**

```powershell
.\synapse-server.exe init "$HOME\synapse-team" --new platform "Platform"
.\synapse-server.exe serve "$HOME\synapse-team" 127.0.0.1:8787
```

To start with a different data source, replace `--new platform "Platform"` in the first command before initializing.

| Option | Data source |
|---|---|
| `--new platform "Platform"` | Empty catalog. Choose your own project ID and display name. |
| `--git /absolute/path/to/catalog main platform` | Latest commit on a local branch. Supply your clone path, branch name and exact `project.id`. |
| `--demo` | Editable sample catalog for trying the portal. |

New project IDs, service IDs and usernames accept up to 63 characters from `a–z`, `0–9` and `-`. Start with a letter and end with a letter or digit. The server refuses to overwrite an existing data directory. If Git initialization fails, run `./synapse-check /absolute/path/to/catalog main` and verify the project ID. For Windows commands below, use `.\synapse-check.exe` and `.\synapse-server.exe`.

Open the URL printed in the terminal and paste your token into **Личный токен** (Personal token). Select **Войти** (Sign in), then [register a service](#create-a-service). Stop the process with **Ctrl+C**.

If startup fails, check directory permissions, the port, and whether another process is using the same data directory. Give each project its own directory and port.

## Quick start on macOS

1. Extract the entire archive and open `Synapse Portal.command` next to `synapse-server`.
2. Choose **1** for an empty team catalog or **2** to explore a sample catalog. The launcher remembers your choice. The example uses fictional data, but the server saves your changes and issues real access tokens.
3. Save the **admin token** in a password manager. The terminal prints it once. When the address appears, open [the local portal](http://127.0.0.1:8787/) and paste the token into **Личный токен**.
4. [Create a service](#create-a-service) or explore the catalog. Use the refresh button next to **Сервисы** (Services) to see changes. Reloading the browser tab signs you out.
5. Press **Ctrl+C** in the terminal to stop the server. Reopen the launcher to resume. Your catalog lives in `~/Library/Application Support/dev.synapse.catalog/portal`, outside the application folder.

To add a portal button to **Проекты** (Projects) in the desktop app, run the following command from the extracted macOS archive. The URL must use HTTPS or local HTTP. Omit paths, credentials, query strings, and fragments.

```sh
SYNAPSE_PORTAL_URL=http://127.0.0.1:8787 ./Synapse.app/Contents/MacOS/synapse-desktop
```

## Create a service

Choose **Создать сервис** (Create service). For a new HTTP service, select a template and enter an ID such as `search-api`, a name, a purpose, and the owning team. The ID and template are fixed once you save.

If the repository field is empty, the portal uses `repo://search-api` for this example. You can update the link after publishing the code.

Select **Скачать ZIP** (Download ZIP) on the service card. Extract the archive, open the service directory, and use the commands for your template.

| Template | Requirement | Test | Start |
|---|---|---|---|
| Go · HTTP | Go 1.22+ | `go test ./...` | `go run .` |
| Node.js · HTTP | Node.js 22+ | `node --test` | `node server.js` |

In a second terminal, check the endpoint registered in the catalog.

```sh
curl -i http://127.0.0.1:8080/health
```

Expect HTTP 200 and `{"status":"ok"}`. If port 8080 is busy, set `PORT=8081` before the start command and adjust the URL. In PowerShell use `curl.exe` and set `$env:PORT = '8081'` before starting the service. Stop it with **Ctrl+C**.

The ZIP also contains a README, Dockerfile, OpenAPI definition, and standalone `catalog.yaml`. Use your team's workflow to create a remote repository, push the code, and deploy it. Synapse leaves those steps to you.

### Register an existing repository

Select **Без шаблона** (No template). Enter the service details manually or, as an administrator, expand **Импорт из GitHub или GitLab**. Select a provider and enter a repository path without a host or `.git` suffix.

| Provider | Example path |
|---|---|
| [GitHub](https://docs.github.com/en/rest/repos/repos#get-a-repository) | `owner/repo` |
| [GitLab.com](https://docs.gitlab.com/api/projects/#retrieve-a-project) | `group/subgroup/repo` |

Click **Загрузить данные** (Load metadata), review the suggested fields, and add the owning team. Everyone with catalog access can see the saved description and link.

For private repositories, use your secrets manager to supply `SYNAPSE_GITHUB_TOKEN` or `SYNAPSE_GITLAB_TOKEN` to the server process. Restrict each token to the read access needed for the intended repositories. All portal administrators can preview metadata accessible to those tokens. Requests without a token are anonymous. The server contacts api.github.com and gitlab.com directly over HTTPS and rejects redirects. For failed previews, check the path, permissions, provider rate limits, and outbound connectivity.

## Project work

**Обзор** (Overview) groups the latest figures, high risks, assigned tasks and upcoming releases by team. Click a count to open its list. The chart retains the latest 120 changes to project or team figures, starting with the first snapshot. A delta compares the two latest points. **Обновить данные** (Refresh) loads other editors' changes. On narrow screens the current section opens the menu.

### Tasks and technical debt

1. Create work by hand, from a service, or from **Качество** (Quality). A gap describes what is missing from the catalog. Check the underlying system before recording debt.
2. Record the impact, risk, owning team and review date. The portal counts distinct direct consumers and orders high risks by this exposure on the overview.
3. Open a saved debt item to add one or more tasks. A task may belong to the project or reference a service, contract, specific consumer link, decision, release and debt item.
4. A blank team defaults to the owner of the consumer, service or contract provider, in that order. Use the exact portal username as the free-text assignee for **Мои задачи** (My tasks). Set priority, due date and status. Everything except done counts as open. Add a comment with the outcome. Closing a task leaves its parent debt open for separate review.
5. If another editor changed the project, copy your draft, close the form, refresh and reconcile before saving. Revision conflicts leave stored data untouched.

Use **Знакомство** (Getting started) to explore a service, its repository, accepted decisions, calls and first task. Follow a neighbor in **Карта связей** (Dependency map) or open a contract to inspect QA scenarios. **Решения** (Decisions) come from Git. In **Инциденты** (Incidents) record a date, affected service, decision, impact and postmortem, then create follow-up work. Incidents awaiting a postmortem appear on the overview.

Admins can prohibit a direct consumer-to-provider dependency under **Настройки** (Settings). The portal flags matching links in Quality and Overview. The catalog gap counter and CLI checker continue to measure catalog completeness.

### Release readiness

Choose **Релизы → Новый релиз** (Releases → New release). Select contracts manually or compare two commits. To enable comparisons, configure names and absolute paths of trusted local clones as JSON before starting the server.

```sh
export SYNAPSE_REPOSITORIES='{"bookings":"/srv/code/bookings","payments":"/srv/code/payments"}'
./synapse-server serve "$HOME/synapse-team"
```

Names accept letters, digits, hyphens, underscores and non-leading dots up to 128 bytes. Match a provider ID or repository basename without `.git`. Check Settings for configured names. If a name is missing, verify JSON and paths and restart. Editors can compare local branches, tags and commits. All participants can see results, including filenames and schema changes. Use only clones approved for the full team. Working files are excluded.

The plan captures the catalog version, commit hashes for Git comparisons, risks, direct and indirect services, teams and QA scenarios. Review skipped files and unmapped changes manually. A plan step can prefill a task. **Подтвердить** (Confirm) records a username and timestamp. Undo incorrect confirmations. Readiness requires confirmation of every step and completion of every task and debt item explicitly assigned to this release. Other matching work is shown for context. Synapse runs no tests or deployments. Create a fresh plan when the inputs change.

### Migrations and issue trackers

Use **Миграции** (Migrations) to select a contract or entire provider service, destination and deadline. Each distinct direct consumer appears once. Click a row to record an assignee and status. Progress always covers the whole migration. Git sync adds new consumers and refreshes team ownership for active migrations. Previous rows remain for review. Completed migrations stay frozen until reopened.

Open a saved task or debt item and expand **Создать задачу в GitHub или GitLab**. Review the destination and content before opening the draft. The URL sends the saved title and description to [GitHub](https://docs.github.com/en/issues/tracking-your-work-with-issues/using-issues/creating-an-issue) or [GitLab.com](https://docs.gitlab.com/user/project/issues/create_issues/). Browser history and provider logs may retain the URL. Keep secrets out of it. Submit in the provider and paste the link back into Synapse. Any HTTP(S) tracker link without embedded credentials is accepted.

Admins can check a linked issue using the [GitHub Issues API](https://docs.github.com/en/rest/issues/issues#get-an-issue) or [GitLab Issues API](https://docs.gitlab.com/api/issues/). Use `https://github.com/owner/repo/issues/123`, `https://gitlab.com/group/repo/-/issues/123` or `/-/work_items/123` without query parameters. For private projects the corresponding integration token needs issue read access. Checking status leaves both systems unchanged apart from the portal audit log.

### Upgrades and capacity

Before upgrading from 0.6, stop the server and make a private backup of the data directory. Start 1.0 with `serve` on the existing directory and verify the project and roles. The first save extends `state.json`. For rollback, stop 1.0 and use a separate 0.6 backup. The old server rejects new fields. Restore brings back the data and access grants as of the backup date.

All users see project work and comments. YAML export, CI and MCP use only the catalog. Git sync preserves work and plans. The server keeps a full snapshot in memory and on disk. A project holds up to 2,000 tasks and debt items combined, 100 comments per item, 200 migrations, 100 releases, 1,000 incidents and 500 active restrictions. Completed records count. Before reaching capacity preserve the old project separately and initialize a new directory from the reviewed Git catalog. Access and unfinished work require manual transfer. A new plan accepts up to 64 contracts, 512 checks and 512 KiB. Split larger changes into smaller comparisons.

## Manage access

| Capability | Viewer | Editor | Admin |
|---|:---:|:---:|:---:|
| Browse, search, inspect quality issues, export YAML | ✓ | ✓ | ✓ |
| Create and edit portal entries, download starter ZIPs | — | ✓ | ✓ |
| Tasks, debt, migrations, release plans and incidents | Read | Edit | Edit |
| Configure dependency restrictions, query provider issue state | — | — | ✓ |
| Cancel registrations, preview repositories, sync Git | — | — | ✓ |
| Issue or revoke tokens, change roles, view the audit log | — | — | ✓ |

Under **Доступ** (Access), enter a username, choose a role, and click **Выдать токен** (Issue token). Share the token through a secure channel. It grants project-wide access according to the current role and remains valid until revoked. To replace a user's token, revoke access and recreate the account.

The web UI protects your own account and the built-in `admin` account from role changes and removal. **Журнал** (Audit log) lists the latest 200 changes and successful integration requests.

**Lost the admin token?** Stop the server and pass the same directory you used for `serve`. For the macOS launcher, replace the path below with `"$HOME/Library/Application Support/dev.synapse.catalog/portal"`.

```sh
./synapse-server rotate-admin "$HOME/synapse-team"
```

Save the new token immediately. The old one stops working. If the directory is locked, check for a running server before retrying. Leave the lock file intact.

## Publish catalog changes through Git

With `--git`, Synapse reads the selected local branch's committed catalog and decision files. Drafts and other branches stay private. Restarts reuse the saved snapshot. Synapse never runs fetch, checkout, commit, or push.

1. **Register a service.** Teammates see the entry when they refresh the catalog.
2. **Prepare a review.** Click **Скачать YAML** (Download YAML) and compare the export with `catalog.yaml` in your clone. Copy the intended changes into a review branch. The export covers the entire catalog. Decision files remain separate in `decisions/*.md`. Export becomes available after the first service is added.
3. **Sync after merge.** Update the server's local branch, then click **Обновить из Git** (Refresh from Git) as an administrator. Once the service entry matches, make future edits through Git. Its ZIP stays available while the service remains in the catalog. Other pending registrations survive the sync.
4. **Resolve conflicts.** The previous snapshot stays available if sync fails. Reconcile conflicting fields or save any ZIP you need and cancel the pending registration from its card. Cancellation removes the portal entry and its ZIP. Retry the sync.

## Run a shared instance

The default `serve` command listens on loopback only. For team access, run a single process on a trusted host with local storage and an HTTPS reverse proxy on a dedicated domain. Forward the `Authorization` header, disable caching, and exclude authorization headers and request and response bodies from logs. Set request size limits, timeouts, and rate limits at the proxy. The process needs read access to a trusted catalog clone and write access to its private data directory.

The directory contains `state.json`, including account roles and token hashes. Keep it private (`0700` on Unix). On Windows, check inherited permissions and restrict access to the server account. Stop the server before copying the directory to secure backup storage. Test restoration in a separate directory on a different port, preserving permissions and the path to the Git clone.

> **Restoring a backup also restores old access grants.** Review accounts, revoke obsolete tokens, and rotate the admin token before reopening access.

### Railway

1. Build the root `Dockerfile`, mount a persistent volume at `/data` and keep one replica. The container checks the mount and runs `serve-proxy /data/portal` as UID 10001. This mode binds to `0.0.0.0:$PORT`. Allow public traffic only via an HTTPS reverse proxy. Use a generated Railway domain on port 8080.
2. For a fresh volume, use a password manager to generate 32 random bytes encoded as 64 hex characters. Save this string as your admin token. Set `SYNAPSE_BOOTSTRAP_SHA256` to the 64-character hex SHA-256 digest of that text with no trailing newline. The first boot creates an empty Synapse project. Existing directories are never overwritten.
3. Verify HTTP 200 at `/`, HTTP 401 at `/api/catalog` without a key and successful sign-in with the token. Remove the variable, redeploy and repeat the checks. Schedule volume backups. Take a snapshot before upgrading. If an upgrade fails, verify the mount and roll back the deployment. If data appears missing, stop and investigate before initializing a new project.

## HTTP API

Use `Authorization: Bearer <token>` for API requests. Send JSON bodies with `Content-Type: application/json`. The body limit is 32 KiB. For **401**, sign in again. For **403**, check your role. For **409**, reload the affected data and reconcile changes before retrying.

| Request | Response or request body |
|---|---|
| `GET /api/catalog` | Current user, catalog, quality issues, source, version, revision, templates, and editable IDs |
| `POST /api/work` | `{revision, change}` / `save_item`, `comment`, `start_migration`, `progress` |
| `POST /api/project` | `{revision, change}` / `incident`, `restrict`, `allow` |
| `POST /api/releases` | `{revision, title, due, contracts:["cancelled"]}` / `{revision, title, due, repository, from, to}` |
| `POST /api/releases/{id}/check` | `{revision, index:0, done:true}` |
| `POST /api/work/{id}/issue` | `{revision}` → `{state:"open"}` / `{state:"closed"}` |
| `GET /api/export` | The project's `catalog.yaml` |
| `POST /api/services` or `PUT /api/services/{id}` | `{service, template, revision}` using the catalog's service fields and `go-http`, `node-http`, or `null` |
| `DELETE /api/services/{id}` | `{revision}` to cancel a portal registration |
| `GET /api/services/{id}/archive` | Starter project ZIP |
| `POST /api/integrations/preview` | `{provider, repository}` with `github` or `gitlab` |
| `POST /api/sync` | `{}` to refresh the Git snapshot |
| `GET /api/users` | Accounts and the access list revision |
| `POST /api/users` | `{name, role}` with `viewer`, `editor`, or `admin`. The response includes the token once. |
| `PUT /api/users/{name}` or `DELETE /api/users/{name}` | `{role, revision}` or `{revision}` respectively |
| `GET /api/audit` | Audit events, newest first |

Use the revision from `GET /api/catalog` for services and the revision from `GET /api/users` for account changes. They advance independently.

The `GET /api/catalog` snapshot also includes `work.items`, `work.migrations`, `history`, `releases`, `repositories`, `incidents` and `policies`. Use the latest snapshot `revision` for project changes. Writes return the new revision and record ID, or `null` for rules. Check indexes start at zero.

Each line below is one `change` object for `/api/work` or `/api/project`. Replace IDs with existing references. To edit an existing record, supply `id` alongside `action` and send all editable fields again. Other item fields include `description`, `team`, `due` and `external`. Use `YYYY-MM-DD` dates, `low`, `medium` or `high` priority and `open`, `doing`, `review` or `done` status. Migration progress excludes `review`. Replace `contract` with `service` to migrate a whole provider.

```json
{"action":"save_item","item":{"kind":"debt","title":"API v1","service":"bookings","priority":"high"}}
{"action":"save_item","item":{"kind":"task","title":"Check refund","status":"doing","assignee":"alex","debt":1,"contract":"cancelled","consumer":"payments","decision":"compat","release":1}}
{"action":"comment","id":2,"text":"Reviewed"}
{"action":"start_migration","title":"Upgrade API","contract":"cancelled","target":"v2","due":"2027-01-15"}
{"action":"progress","id":1,"consumer":"payments","status":"done","assignee":"alex"}
{"action":"incident","date":"2026-12-10","title":"Refund delay","service":"payments","decision":"compat","impact":"Two orders","postmortem":""}
{"action":"restrict","consumer":"payments","provider":"bookings","reason":"Use the gateway"}
{"action":"allow","consumer":"payments","provider":"bookings"}
```
