# Herald HTTP API

All request and response bodies are JSON unless noted. Timestamps are RFC 3339 in UTC.

## Authentication

| Credential | Format | Used for |
| --- | --- | --- |
| Application token | `app_` + 32 chars | Publishing messages (`POST /message`) only |
| Client token | `cli_` + 32 chars | Everything a signed-in user can do |
| HTTP Basic | `user:password` | Same as a client token (handy for bootstrapping) |

Tokens are accepted, in this order of precedence, from:

1. the `X-Herald-Key: <token>` header
2. the `Authorization: Bearer <token>` header
3. the `?token=<token>` query parameter (useful for WebSocket and EventSource)

Tokens are returned **only once**, when they are created or rotated. Herald stores only their SHA-256 hash.

## Errors

```json
{ "error": "Bad Request", "error_code": 400, "error_description": "priority must be between 0 and 10" }
```

| Status | Meaning |
| --- | --- |
| 400 | Invalid input |
| 401 | Missing or invalid credentials |
| 403 | Authenticated but not allowed (e.g. not an admin) |
| 404 | Resource not found, or not owned by you |
| 409 | Name already taken |
| 429 | Rate limited; see the `Retry-After` header |

## Messages

### `POST /message` (application token)

The request body can be in any of these formats:

- **`application/json`**: `{"message": "...", "title": "...", "priority": 0-10, "extras": {...}}`
- **`application/x-www-form-urlencoded`**: `message=...&title=...&priority=...`. If none of these fields are present, the raw body is used as the message, so `curl -d "text"` just works.
- **any other content type** (e.g. `text/plain`): the raw body is the message.

`title` and `priority` may also be given as query parameters or as `X-Title` / `X-Priority` headers.

When omitted:

- `title` defaults to the application's name.
- `priority` defaults to the application's `default_priority`.

`extras` must be a JSON object. It is stored and delivered as-is, so you can use it for client hints such as URLs or content types.

Limits:

- `message`: 64 KiB
- `title`: 250 bytes

Response:

```json
{ "id": 42, "app_id": 1, "title": "Deploy", "message": "v1.4.2 is live", "priority": 6,
  "extras": { "url": "https://example.com" }, "date": "2026-01-01T12:00:00Z" }
```

### `GET /message` and `GET /application/{id}/message` (client)

| Query | Description |
| --- | --- |
| `limit` | 1–200, default 50 |
| `since` | Only messages with an id **lower** than this (the pagination cursor) |
| `q` | Case-insensitive substring search over title and message |
| `min_priority` | Only messages with at least this priority |

Response:

```json
{ "messages": [ ... newest first ... ],
  "paging": { "size": 50, "limit": 50, "since": null, "next": 1234 } }
```

To fetch the next (older) page, pass `paging.next` as `since`. `next` is `null` on the last page.

### `DELETE /message/{id}`, `DELETE /message`, `DELETE /application/{id}/message` (client)

Each returns `204 No Content`.

## Streaming

Both stream endpoints deliver message objects (the same shape as above) and accept these query parameters:

| Query | Description |
| --- | --- |
| `appid` | Only messages of this application |
| `min_priority` | Only messages with at least this priority |
| `after` | Replay stored messages with an id greater than this before going live (up to 1000) |

Replay and live delivery are stitched together without gaps or duplicates.

### `GET /stream` (WebSocket)

- Each message arrives as a text frame containing JSON.
- The server sends a ping every 30 seconds.
- The connection is closed when its client is deleted, its user is deleted, or the server shuts down.

### `GET /stream/sse` (Server-Sent Events)

- Each event's `id` is the message id. Browsers' `EventSource` resends it as `Last-Event-ID` when reconnecting, and Herald treats that header like `after`, so reconnects never lose messages.
- Keep-alive comments are sent periodically.

## Applications (client)

| Endpoint | Body | Notes |
| --- | --- | --- |
| `GET /application` | | Lists your applications |
| `POST /application` | `{"name", "description"?, "default_priority"?}` | `201`; the response includes `token` |
| `GET /application/{id}` | | |
| `PUT /application/{id}` | `{"name"?, "description"?, "default_priority"?}` | Partial update |
| `DELETE /application/{id}` | | Also deletes its messages |
| `POST /application/{id}/token` | | Rotates the token; the old one stops working immediately |

Application objects have these fields:

- `id`
- `name`
- `description`
- `default_priority`
- `created_at`
- `last_used` (refreshed at most once a minute)

## Clients (client)

| Endpoint | Body | Notes |
| --- | --- | --- |
| `GET /client` | | |
| `POST /client` | `{"name"}` | `201`; the response includes `token` |
| `PUT /client/{id}` | `{"name"}` | |
| `DELETE /client/{id}` | | Revokes the token and closes the client's open streams |

## Users

| Endpoint | Auth | Body |
| --- | --- | --- |
| `GET /current/user` | client | |
| `POST /current/user/password` | client | `{"password"}` (at least 8 characters) |
| `GET /user` | admin | |
| `POST /user` | admin, or anyone when registration is enabled | `{"name", "password", "admin"?}` |
| `GET /user/{id}` | admin | |
| `PUT /user/{id}` | admin | `{"name"?, "password"?, "admin"?}` |
| `DELETE /user/{id}` | admin | |

Two safety rules apply:

- The last admin cannot be demoted.
- Admins cannot delete themselves.

## Operations

- `GET /health`: `{"health":"green","database":"green"}`, or `503` if the database is unreachable.
- `GET /version`: `{"name":"herald","version":"x.y.z"}`
- `GET /metrics`: Prometheus text format. Series:
  - `herald_messages_published_total`
  - `herald_messages_delivered_total`
  - `herald_rate_limited_total`
  - `herald_websocket_connections`
  - `herald_sse_connections`
  - `herald_connected_users`
  - `herald_uptime_seconds`
