# Changelog

All notable changes to this project are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0] - 2026-12-15

### Added

- REST API for publishing messages as JSON, form data or plain text, with header and query fallbacks.
- Real-time delivery over WebSocket (`/stream`) and Server-Sent Events (`/stream/sse`):
  - filtering by application and minimum priority
  - gap-free replay via `after` / `Last-Event-ID`
- Applications, clients and users:
  - hashed, prefixed tokens (`app_…`, `cli_…`)
  - token rotation
  - Argon2id passwords
- Admin user management with optional self-registration.
- Per-application token-bucket rate limiting.
- Retention by message age and per-application message count.
- Keyset pagination, full-text search and priority filters for message history.
- Embedded web UI with live updates and desktop notifications.
- `herald send` (stdin-friendly) and `herald listen` (auto-resuming) CLI commands.
- `/health`, `/version` and Prometheus `/metrics` endpoints.
- Docker image, docker-compose file, CI and release workflows.

[Unreleased]: https://github.com/gopal-gautam/herald/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/gopal-gautam/herald/releases/tag/v0.1.0
