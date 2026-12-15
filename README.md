<div align="center">

# 📯 Herald

**A fast, self-hosted push notification server written in Rust.**

Send a notification from any script with one `curl`, and receive it instantly on every device over WebSocket or Server-Sent Events.

[![CI](https://github.com/gopal-gautam/herald/actions/workflows/ci.yml/badge.svg)](https://github.com/gopal-gautam/herald/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.88%2B-orange.svg)](https://www.rust-lang.org)

</div>

---

```bash
curl -H "X-Herald-Key: app_..." -d "Backup finished ✅" https://herald.example.com/message
```

Herald is a single small binary. It has no external services to run: data lives in an embedded SQLite database, and a web UI is built in.

## ✨ Features

- **Trivial publishing.** Send JSON, form data or a plain-text body. Title and priority can come from the body, the query string or `X-Title`/`X-Priority` headers.
- **Real-time delivery** over **WebSocket** and **Server-Sent Events**, with per-stream filters by application and minimum priority.
- **Gap-free reconnects.** Streams accept `after=<id>` (or the standard `Last-Event-ID` header) and replay missed messages before going live, with no duplicates.
- **Secure by default.**
  - Tokens are stored only as SHA-256 hashes and shown once.
  - Passwords are hashed with Argon2id.
  - Publish tokens (`app_…`) and read tokens (`cli_…`) are scoped separately.
  - Revoking a client instantly closes its open streams.
- **Multi-user** with admin management and optional self-registration.
- **Per-application rate limiting** (token bucket) to protect against runaway scripts.
- **Retention policies** by message age and/or per-application message count.
- **Search and pagination**: keyset pagination, case-insensitive full-text search and priority filtering.
- **Built-in web UI** with live updates and desktop notifications.
- **Developer CLI**:
  - `herald send` works with pipes (`make 2>&1 | tail | herald send`).
  - `herald listen` streams messages to your terminal and resumes automatically after a disconnect.
- **Observability**: Prometheus `/metrics`, `/health` and structured logs.
- **Efficient**:
  - async Rust (Tokio + axum)
  - each message is serialized once for all subscribers
  - SQLite in WAL mode
  - idle broadcast channels are garbage-collected
  - `last_used` writes are throttled

## 🚀 Quick start

### Docker

```bash
docker run -d --name herald -p 8080:8080 -v herald-data:/data \
  -e HERALD_ADMIN_PASSWORD=change-me ghcr.io/gopal-gautam/herald:latest
```

Or use the included [`docker-compose.yml`](docker-compose.yml).

### From source

```bash
cargo install --git https://github.com/gopal-gautam/herald
herald serve --admin-password change-me
```

Prebuilt binaries for Linux, macOS and Windows are attached to every [release](https://github.com/gopal-gautam/herald/releases).

Then open <http://localhost:8080> and sign in as `admin`. If you don't set a password, Herald generates one on first start and prints it in the log.

## 📬 Usage

**1. Create an application** (a message *producer*) and copy its token. You can do this in the web UI or with:

```bash
curl -u admin:change-me -H "Content-Type: application/json" \
  -d '{"name":"backups","description":"nightly jobs"}' http://localhost:8080/application
# => {"id":1,"name":"backups",...,"token":"app_7rZ..."}
```

**2. Publish messages** in whichever style suits you:

```bash
# Plain text
curl -H "X-Herald-Key: app_7rZ..." -d "Backup finished" http://localhost:8080/message

# Title and priority via headers
curl -H "X-Herald-Key: app_7rZ..." -H "X-Title: Disk" -H "X-Priority: 9" \
  -d "Disk /dev/sda1 is 95% full" http://localhost:8080/message

# JSON, with arbitrary structured extras
curl -H "Authorization: Bearer app_7rZ..." -H "Content-Type: application/json" \
  -d '{"title":"Deploy","message":"v1.4.2 is live","priority":6,"extras":{"url":"https://example.com"}}' \
  http://localhost:8080/message

# The CLI (reads stdin when no message is given)
export HERALD_URL=http://localhost:8080 HERALD_APP_TOKEN=app_7rZ...
herald send -t "Build" -p 8 "build #42 failed"
cargo test 2>&1 | tail -n 20 | herald send -t "Test results"
```

**3. Receive messages** with a client token (`cli_…`, created via `POST /client` or by signing in to the web UI):

```bash
# Terminal (auto-reconnects and resumes)
HERALD_CLIENT_TOKEN=cli_... herald listen --min-priority 5

# Server-Sent Events
curl -N -H "X-Herald-Key: cli_..." http://localhost:8080/stream/sse

# WebSocket
websocat "ws://localhost:8080/stream?token=cli_...&appid=1"
```

```js
// Browser: EventSource reconnects and resumes on its own via Last-Event-ID
const es = new EventSource("/stream/sse?token=cli_...");
es.onmessage = (e) => console.log(JSON.parse(e.data));
```

## ⚙️ Configuration

Every option can be set as a flag or an environment variable.

| Flag | Environment | Default | Description |
| --- | --- | --- | --- |
| `--listen` | `HERALD_LISTEN` | `0.0.0.0:8080` | Bind address |
| `--database` | `HERALD_DATABASE` | `herald.db` | SQLite file (`:memory:` for ephemeral) |
| `--admin-user` | `HERALD_ADMIN_USER` | `admin` | Initial admin name |
| `--admin-password` | `HERALD_ADMIN_PASSWORD` | *generated* | Initial admin password (first start only) |
| `--retention-days` | `HERALD_RETENTION_DAYS` | `0` | Delete messages older than N days (0 = never) |
| `--max-messages-per-app` | `HERALD_MAX_MESSAGES_PER_APP` | `0` | Keep at most N messages per application (0 = unlimited) |
| `--rate-limit-per-minute` | `HERALD_RATE_LIMIT` | `120` | Publish limit per application (0 = unlimited) |
| `--cors-origins` | `HERALD_CORS_ORIGINS` | *(none)* | Comma-separated allowed origins, or `*` |
| `--registration` | `HERALD_REGISTRATION` | `false` | Allow anyone to sign up as a non-admin user |

Log verbosity is controlled with `RUST_LOG` (e.g. `RUST_LOG=herald=debug`).

Run Herald behind a TLS-terminating reverse proxy (Caddy, nginx, Traefik) in production. If you use nginx, enable WebSocket upgrades and disable buffering for `/stream/sse`.

## 📖 API

The full reference is in [`docs/API.md`](docs/API.md). Summary:

| Method & path | Auth | Description |
| --- | --- | --- |
| `POST /message` | app token | Publish a message |
| `GET /message` | client | List messages (`limit`, `since`, `q`, `min_priority`) |
| `DELETE /message`, `DELETE /message/{id}` | client | Delete all / one message |
| `GET/POST /application` | client | List / create applications |
| `GET/PUT/DELETE /application/{id}` | client | Read / update / delete an application |
| `POST /application/{id}/token` | client | Rotate an application token |
| `GET/DELETE /application/{id}/message` | client | List / delete an application's messages |
| `GET/POST /client`, `PUT/DELETE /client/{id}` | client | Manage clients |
| `GET /stream` | client | WebSocket stream (`appid`, `min_priority`, `after`) |
| `GET /stream/sse` | client | Server-Sent Events stream (same filters, `Last-Event-ID`) |
| `GET /current/user`, `POST /current/user/password` | client | Your account |
| `GET/POST /user`, `GET/PUT/DELETE /user/{id}` | admin | User management |
| `GET /health`, `/version`, `/metrics` | none | Operations |

"client" auth means a `cli_` token **or** HTTP Basic credentials. Tokens can be sent as an `X-Herald-Key` header, an `Authorization: Bearer` header, or a `token` query parameter.

## 🏗️ Architecture

```
            app_ token                                     cli_ token
 scripts ──POST /message──▶ ┌────────────────────────────┐ ──WebSocket /stream──▶ browsers
 CI jobs                    │ axum handlers              │ ──SSE /stream/sse────▶ CLI, phones
 cron                       │   │ rate limiter           │ ──GET /message───────▶ history
                            │   ▼                        │
                            │ SQLite (WAL) ──▶ Hub ──────┼─ per-user broadcast channels
                            └────────────────────────────┘
```

The source is organized as follows:

- `src/api/`: HTTP handlers
- `src/hub.rs`: real-time fan-out
- `src/db.rs`: persistence
- `src/auth.rs`: authentication extractors
- `src/cli.rs`: `send` and `listen` clients
- `ui/index.html`: the embedded web UI

## 🤝 Contributing

Contributions are welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md) and our [Code of Conduct](CODE_OF_CONDUCT.md). Report security issues privately as described in [SECURITY.md](SECURITY.md).

## 📄 License

[MIT](LICENSE) © Gopal Gautam
