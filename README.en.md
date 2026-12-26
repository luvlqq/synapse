<p align="center">
  <img src="desktop/icon.svg" width="92" alt="">
</p>
<h1 align="center">Synapse</h1>
<p align="center">
  <strong>A service catalog, dependency map and release checklist for engineering teams</strong><br>
  Find the owner of an API, trace its consumers and see what to test before you ship.
</p>
<p align="center">
  <a href="README.md">Русский</a> &nbsp;|&nbsp; <b>English</b>
</p>
<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="#trace-a-booking-cancellation">Walkthrough</a> ·
  <a href="#create-a-service-from-a-template">Templates</a> ·
  <a href="server/README.en.md">Server and API</a> ·
  <a href="docs/guide.en.md">macOS, CI and MCP</a>
</p>

![Synapse dependency map. The web app calls the booking API, which publishes cancellation events to Payments and Notifications](docs/screenshots/map.jpg)

**What happens if you change the format of `booking.cancelled`?** Two services subscribe to the event. Payments must issue exactly one refund even if it receives both versions. Notifications has no documented test for this case. Follow a connection in Synapse to find the code, the team's decision and the QA scenario.

## Quick start

You'll need Git, Rust with Cargo and a C compiler. The project has been tested on Apple Silicon with Rust 1.100 and Xcode Command Line Tools. The server includes the web UI. The interface is currently in Russian, so the guides pair button labels with their English meanings.

```sh
git clone https://github.com/luvlqq/synapse.git
cd synapse
cargo build --locked --release -p synapse-server
./target/release/synapse-server init "$HOME/synapse-demo" --demo
./target/release/synapse-server serve "$HOME/synapse-demo"
```

1. Save the `admin` token that `init` prints once. The server creates the demo directory, so choose a path that doesn't exist yet.
2. When the server prints its address, open [127.0.0.1:8787](http://127.0.0.1:8787/) and paste the token. Select **Уведомления** (Notifications) to see the owner, event subscription and two missing items.
3. Press **Ctrl+C** to stop. Next time, run only the last command.

![The web portal shows the Notifications service, its owning team and two gaps, a missing documentation link and a missing QA scenario](docs/screenshots/catalog.jpg)

<details>
<summary><b>Run the desktop client or build the macOS bundle</b></summary>

From the repository root, launch the desktop app to explore the built-in examples. They work offline without a server or token.

```sh
cargo run --locked -p synapse-desktop
```

Run `sh desktop/bundle-macos.sh` to package the desktop app, portal, CLI and MCP server. Extract the ZIP from `target/release/gpui/` and open `Synapse.app` or `Synapse Portal.command`. The script uses a local ad hoc signature.

</details>

## Trace a booking cancellation

In the macOS app, open **Проекты → Бронирования → Карта** (Projects → Bookings → Map). The green arrow traces `DELETE /bookings/{id}`. The two purple arrows trace delivery of the event.

1. Select either purple connection and open **Что проверить** (What to test). The Payments scenario lists a precondition, an action, the expected result and a link to the automated test.
2. Open **Решения** (Decisions) and read the [compatibility decision](demo/decisions/compat.md). The queue may replay an older event, which explains why the test expects exactly one full refund.
3. Open **Качество** (Quality) and find Notifications among the four gaps. You can now see which scenario to add to the [catalog](demo/catalog.yaml).

| What to test for each subscriber | Gaps in the catalog |
|:---:|:---:|
| [![Cancellation event and refund check](docs/screenshots/impact.jpg)](docs/screenshots/impact.jpg) | [![Documentation, schema versions and QA coverage](docs/screenshots/quality.jpg)](docs/screenshots/quality.jpg) |

For your own services, open **Анализ кода** (Code analysis) and select a folder of local Git repositories. Verify the suggested connections in the source before adding them to the catalog. In **Изменения** (Changes), compare two commits and copy a Markdown report for QA.

## Create a service from a template

<table>
<tr>
<td width="46%">
<img src="docs/screenshots/template.jpg" alt="The web portal form for a Go service called refunds">
</td>
<td valign="top">

In the portal, choose **Создать сервис** (Create service). Pick **Go · HTTP** or **Node.js · HTTP**, set the ID to `refunds` and enter a name, purpose and owning team.

Save the service and select **Скачать ZIP** (Download ZIP). The archive includes source code, tests, a Dockerfile, an OpenAPI definition and a `catalog.yaml`. The shared catalog also lists the new `GET /health` contract.

For an existing service, choose **Без шаблона** (No template). An administrator can prefill the form with metadata from GitHub or GitLab.com. Check the description and owner before saving.

Your team controls repository creation and deployment.

</td>
</tr>
</table>

Inside the extracted `refunds` directory, run the commands for the template you chose.

| Go 1.22+ | Node.js 22+ |
|---|---|
| `go test ./...` | `node --test` |
| `go run .` | `node server.js` |

In a second terminal, run `curl http://127.0.0.1:8080/health`. The running service returns `{"status":"ok"}`.

## Work with your team

| Role | Permissions |
|---|---|
| Viewer | Search the catalog, inspect services and quality gaps, export YAML |
| Editor | Viewer permissions plus registering services, editing portal entries and downloading starter projects |
| Admin | Editor permissions plus managing access, viewing the audit log, importing metadata, syncing Git and cancelling registrations |

<details>
<summary><b>Grant access</b></summary>

In **Доступ** (Access), enter a username and choose a role. Select **Выдать токен** (Issue token) and send it to the user over a secure channel. The token disappears when you close the dialog. You can change a role or revoke access later.

![The team access screen with an administrator, an editor and a viewer](docs/screenshots/access.jpg)

</details>

Each server hosts one project and listens on loopback. Use an HTTPS reverse proxy for shared access. In Git mode, the server reads a commit from the configured local branch. Export new registrations as YAML, review them in Git, then sync the branch after merging. Working tree drafts stay local.

## Documentation

| Task | Guide |
|---|---|
| Connect a catalog, manage access and back up your data | [Server operations](server/README.en.md) · [HTTP API](server/README.en.md#http-api) |
| Discover dependencies and review changes | [Code discovery](docs/guide.en.md#map-a-codebase) · [QA handoff](docs/guide.en.md#prepare-a-qa-handoff) |
| Check a catalog in CI or query it from Codex | [synapse-check](docs/guide.en.md#check-a-branch-in-ci) · [MCP](docs/guide.en.md#connect-codex-over-mcp) |
| Explore the data model | [Catalog format](docs/guide.en.md#catalog-format-1) · [Bookings](demo/catalog.yaml) · [Prometheus](pilot/README.md) |
| Build and test the project | [Developer commands](docs/guide.en.md#build-and-test-on-macos) |
