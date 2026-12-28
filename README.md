<p align="center">
  <img src="desktop/icon.svg" width="80" alt="">
</p>
<h1 align="center">Synapse</h1>
<p align="center">
  <strong>A self-hosted developer portal for teams that run many services.</strong><br>
  Find the owner of an API, trace its consumers and decide what to test before you ship.
</p>
<p align="center">
  <b>English</b> · <a href="README.ru.md">Русский</a>
</p>
<p align="center">
  <a href="https://github.com/luvlqq/synapse/releases/tag/v1.0.0">Download 1.0.0</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="server/README.md">Team portal</a> ·
  <a href="docs/guide.en.md">Desktop, CI and MCP</a>
</p>

![Desktop dependency map with ten services connected by HTTP, gRPC and events](docs/screenshots/dependencies.jpg)

**Who needs to know when an API changes?** Follow a connection to see which team owns each side, where the call happens and which tests cover it. Synapse keeps that information in a service catalog your team can review in Git.

[Explore the catalog behind this map](docs/example/catalog.yaml) · [Learn how to build your own](docs/guide.en.md#map-a-codebase)

## From a code change to a test plan

1. **Map your services.** Scan local Git repositories on macOS. Inspect the definitions and call sites behind suggested links, then save the ones you confirm to a draft.
2. **Review a change.** Compare two Git revisions. Trace changed contracts to direct consumers and follow possible second-hop dependencies. Export a Markdown report with owners, evidence and QA scenarios.
3. **Keep the catalog current.** Run `synapse-check` in CI to flag missing owners, schema versions, runbooks and tests. Give an MCP client read-only access to the same committed catalog.

<details>
<summary><b>See how Synapse flags missing checks</b></summary>

![The desktop quality view shows documentation for nine of ten services and QA scenarios for three of eight connections](docs/screenshots/coverage.jpg)

The catalog records three QA scenarios for eight connections. Select a gap to add the missing scenario or link a test. Coverage here measures what the team has documented.

</details>

## Project work in Synapse 1.0

In the [team portal](server/README.md#project-work), create a task from a quality finding, link debt to a contract and track each consumer through a migration. Compare commits or choose contracts by hand. The release plan shows whose checks are outstanding. The example below uses demonstration data.

![Project overview with the debt trend, risks, assigned work and an upcoming release](docs/screenshots/overview.png)

## A shared catalog for your team

Search by service, filter by team or lifecycle, and open the repository, documentation or on-call runbook from one place. Start with an empty project or connect an existing Git catalog.

![Web catalog with the Identity Service selected, showing the owning team, links and gRPC contract](docs/screenshots/catalog.jpg)

<details>
<summary><b>Register a repository or start a service</b></summary>

Import repository details from GitHub or GitLab.com, or generate a Go or Node.js HTTP service. Each starter ZIP includes a health endpoint, a test, a Dockerfile, an OpenAPI definition and a catalog entry.

![A newly registered service with a Go starter ZIP and its health endpoint](docs/screenshots/template.jpg)

[Build and run your first service](server/README.md#create-a-service)

</details>

<details>
<summary><b>Manage access and review changes</b></summary>

Viewers can browse and export the catalog. Editors can register services and download starter projects. Admins can manage access, refresh the Git snapshot and inspect the audit log.

![The web portal shows admin, editor and viewer roles for three accounts](docs/screenshots/access.jpg)

[See the permissions table](server/README.md#manage-access)

</details>

## Quick start

[Back up the data directory](server/README.md#upgrades-and-capacity) before upgrading from 0.6.

Download and extract a [Synapse 1.0.0 release](https://github.com/luvlqq/synapse/releases/tag/v1.0.0). Every archive includes the web server, CI checker, MCP server and English and Russian setup guides.

| Platform | Download | Includes |
|---|---|---|
| macOS · Apple Silicon | [ARM64 ZIP](https://github.com/luvlqq/synapse/releases/download/v1.0.0/Synapse-1.0.0-macos-arm64.zip) | Desktop app, portal launcher and all three tools |
| Linux · Intel or AMD | [x86-64 tar.gz](https://github.com/luvlqq/synapse/releases/download/v1.0.0/Synapse-1.0.0-linux-x86_64.tar.gz) | Server and CLI tools |
| Linux · ARM | [ARM64 tar.gz](https://github.com/luvlqq/synapse/releases/download/v1.0.0/Synapse-1.0.0-linux-arm64.tar.gz) | Server and CLI tools |
| Windows · Intel or AMD | [x86-64 ZIP](https://github.com/luvlqq/synapse/releases/download/v1.0.0/Synapse-1.0.0-windows-x86_64.zip) | Server and CLI tools |

[SHA-256 checksums](https://github.com/luvlqq/synapse/releases/download/v1.0.0/SHA256SUMS) · [Build from source](server/README.md#get-the-tools)

**Start the web portal** from a terminal in the extracted folder. Choose a new data directory. Save the admin token printed by the first command. You will see it only once.

```sh
./synapse-server init "$HOME/synapse-team" --new platform "Engineering Platform"
./synapse-server serve "$HOME/synapse-team"
```

<details>
<summary>Windows PowerShell</summary>

```powershell
.\synapse-server.exe init "$HOME\synapse-team" --new platform "Engineering Platform"
.\synapse-server.exe serve "$HOME\synapse-team"
```

</details>

Open [127.0.0.1:8787](http://127.0.0.1:8787/), sign in with the token and select **Создать сервис** (Create service). Press **Ctrl+C** to stop. Run only `serve` to restart. For team access, [configure an HTTPS reverse proxy](server/README.md#run-a-shared-instance).

**On macOS**, open `Synapse.app` to explore a local project offline or `Synapse Portal.command` to start the web portal. The macOS build has an ad hoc signature and has not been notarized by Apple.

The interface is in Russian. The English guides translate on-screen labels and walk through each step.

## Guides

| I want to… | Start here |
|---|---|
| Set up a shared catalog | [Git workflow](server/README.md#publish-catalog-changes-through-git) · [Roles](server/README.md#manage-access) · [HTTP API](server/README.md#http-api) |
| Document services and contracts | [Catalog format](docs/guide.en.md#catalog-format-1) · [Architecture decisions](docs/guide.en.md#record-a-decision) |
| Review release risks | [QA handoff](docs/guide.en.md#prepare-a-qa-handoff) · [Quality rules](docs/guide.en.md#close-quality-gaps) |
| Automate catalog checks | [CI exit codes](docs/guide.en.md#check-a-branch-in-ci) · [MCP tools](docs/guide.en.md#connect-codex-over-mcp) |
