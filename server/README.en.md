# Synapse team portal

[Русский](README.md) · **English** · [Project overview](../README.en.md)

One server hosts one project catalog. The `synapse-server` binary includes the web UI and both service templates. You only need Git on the server if you connect a catalog repository.

[Quick start](#quick-start-on-macos) · [Command line](#run-from-the-command-line) · [Services](#create-a-service) · [Access](#manage-access) · [Git](#publish-catalog-changes-through-git) · [Operations](#run-a-shared-instance) · [API](#http-api)

## Quick start on macOS

1. Extract the entire archive and open `Synapse Portal.command` next to `synapse-server`.
2. Choose **1** for an empty team catalog or **2** to explore the booking example. The launcher remembers your choice. The example uses fictional data, but the server saves your changes and issues real access tokens.
3. Save the **admin token** in a password manager. The terminal prints it once. When the address appears, open [the local portal](http://127.0.0.1:8787/) and paste the token into **Личный токен**.
4. [Create a service](#create-a-service) or explore the catalog. Use the refresh button next to **Сервисы** (Services) to see changes. Reloading the browser tab signs you out.
5. Press **Ctrl+C** in the terminal to stop the server. Reopen the launcher to resume. Your catalog lives in `~/Library/Application Support/dev.synapse.catalog/portal`, outside the application folder.

## Run from the command line

Use this route if you want to name your project, connect a local Git clone, or run the server from source. From the repository root, build the server and the optional catalog checker.

```sh
cargo build --locked --release -p synapse-server -p synapse-core --bins
cd target/release
```

If you already extracted the macOS archive, open a terminal in the folder containing `synapse-server` and skip the build.

**Initialize once.** Choose one command below. Use a new directory outside repositories and shared drives. Its parent must exist. For Git, replace the path, local branch, and expected `project.id` with your own values.

New project IDs, service IDs, and usernames accept up to 63 characters from `a–z`, `0–9`, and `-`. Start with a letter and end with a letter or digit.

```sh
# Start with an empty project
./synapse-server init "$HOME/synapse-team" --new platform "Platform"

# Or read the latest commit on a local branch
./synapse-server init "$HOME/synapse-team" --git /absolute/path/to/catalog main booking

# Or load the booking example
./synapse-server init "$HOME/synapse-team" --demo
```

On success, `init` prints only the administrator’s token. Keep it out of logs and chat. If the directory exists, `init` stops without overwriting it. If Git initialization fails, run `./synapse-check /absolute/path/to/catalog main` and verify the project ID.

**Start the server.** Run this command again whenever you want to resume.

```sh
./synapse-server serve "$HOME/synapse-team" 127.0.0.1:8787
```

Open the URL printed in the terminal. If startup fails, check directory permissions, the port, and whether another process is using the same data directory. Give each project its own directory and port.

To add a portal button to **Проекты** (Projects) in the desktop app, run the following command from the extracted macOS archive. The URL must use HTTPS or local HTTP. Omit paths, credentials, query strings, and fragments.

```sh
SYNAPSE_PORTAL_URL=http://127.0.0.1:8787 ./Synapse.app/Contents/MacOS/synapse-desktop
```

## Create a service

Choose **Создать сервис** (Create service). For a new HTTP service, select a template and enter an ID such as `refunds`, a name, a purpose, and the owning team. The ID and template are fixed once you save.

If the repository field is empty, the portal uses `repo://refunds` for this example. You can update the link after publishing the code.

Select **Скачать ZIP** (Download ZIP) on the service card. Extract the archive, open the service directory, and use the commands for your template.

| Template | Requirement | Test | Start |
|---|---|---|---|
| Go · HTTP | Go 1.22+ | `go test ./...` | `go run .` |
| Node.js · HTTP | Node.js 22+ | `node --test` | `node server.js` |

In a second terminal, check the endpoint registered in the catalog.

```sh
curl -i http://127.0.0.1:8080/health
```

Expect HTTP 200 and `{"status":"ok"}`. If port 8080 is busy, set `PORT=8081` before the start command and adjust the URL. Stop the service with **Ctrl+C**.

The ZIP also contains a README, Dockerfile, OpenAPI definition, and standalone `catalog.yaml`. Use your team's workflow to create a remote repository, push the code, and deploy it. Synapse leaves those steps to you.

### Register an existing repository

Select **Без шаблона** (No template). Enter the service details manually or, as an administrator, expand **Импорт из GitHub или GitLab**. Select a provider and enter a repository path without a host or `.git` suffix.

| Provider | Example path |
|---|---|
| [GitHub](https://docs.github.com/en/rest/repos/repos#get-a-repository) | `owner/repo` |
| [GitLab.com](https://docs.gitlab.com/api/projects/#retrieve-a-project) | `group/subgroup/repo` |

Click **Загрузить данные** (Load metadata), review the suggested fields, and add the owning team. Everyone with catalog access can see the saved description and link.

For private repositories, use your secrets manager to supply `SYNAPSE_GITHUB_TOKEN` or `SYNAPSE_GITLAB_TOKEN` to the server process. Restrict each token to the read access needed for the intended repositories. All portal administrators can preview metadata accessible to those tokens. Requests without a token are anonymous. The server contacts api.github.com and gitlab.com directly over HTTPS and rejects redirects. For failed previews, check the path, permissions, provider rate limits, and outbound connectivity.

## Manage access

| Capability | Viewer | Editor | Admin |
|---|:---:|:---:|:---:|
| Browse, search, inspect quality issues, export YAML | ✓ | ✓ | ✓ |
| Create and edit portal entries, download starter ZIPs | — | ✓ | ✓ |
| Cancel registrations, preview repositories, sync Git | — | — | ✓ |
| Issue or revoke tokens, change roles, view the audit log | — | — | ✓ |

Under **Доступ** (Access), enter a username, choose a role, and click **Выдать токен** (Issue token). Share the token through a secure channel. It grants project-wide access according to the current role and remains valid until revoked. To replace a user's token, revoke access and recreate the account.

The web UI protects your own account and the built-in `admin` account from role changes and removal. **Журнал** (Audit log) lists the latest 200 changes and successful repository previews.

**Lost the admin token?** Stop the server and run the following command with the actual data directory. This example uses the macOS launcher's directory.

```sh
./synapse-server rotate-admin "$HOME/Library/Application Support/dev.synapse.catalog/portal"
```

Save the new token immediately. The old one stops working. If the directory is locked, check for a running server before retrying. Leave the lock file intact.

## Publish catalog changes through Git

With `--git`, Synapse reads the selected local branch's committed catalog and decision files. Drafts and other branches stay private. Restarts reuse the saved snapshot. Synapse never runs fetch, checkout, commit, or push.

1. **Register a service.** Teammates see the entry when they refresh the catalog.
2. **Prepare a review.** Click **Скачать YAML** (Download YAML) and compare the export with `catalog.yaml` in your clone. Copy the intended changes into a review branch. The export covers the entire catalog. Decision files remain separate in `decisions/*.md`. Export becomes available after the first service is added.
3. **Sync after merge.** Update the server's local branch, then click **Обновить из Git** (Refresh from Git) as an administrator. Once the service entry matches, make future edits through Git. Its ZIP stays available while the service remains in the catalog. Other pending registrations survive the sync.
4. **Resolve conflicts.** The previous snapshot stays available if sync fails. Reconcile conflicting fields or save any ZIP you need and cancel the pending registration from its card. Cancellation removes the portal entry and its ZIP. Retry the sync.

## Run a shared instance

Synapse listens on loopback only. For team access, run a single process on a trusted host with local storage and an HTTPS reverse proxy on a dedicated domain. Forward the `Authorization` header, disable caching, and exclude authorization headers and request and response bodies from logs. Set request size limits, timeouts, and rate limits at the proxy. The process needs read access to a trusted catalog clone and write access to its private data directory.

The directory contains `state.json`, including account roles and token hashes. Keep it private (`0700` on Unix). Stop the server before copying the directory to secure backup storage. Test restoration in a separate directory on a different port, preserving permissions and the path to the Git clone.

> **Restoring a backup also restores old access grants.** Review accounts, revoke obsolete tokens, and rotate the admin token before reopening access.

## HTTP API

Use `Authorization: Bearer <token>` for API requests. Send JSON bodies with `Content-Type: application/json`. The body limit is 32 KiB. For **401**, sign in again. For **403**, check your role. For **409**, reload the affected data and reconcile changes before retrying.

| Request | Response or request body |
|---|---|
| `GET /api/catalog` | Current user, catalog, quality issues, source, version, revision, templates, and editable IDs |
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
