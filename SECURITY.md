# Security Policy

## Supported versions

Security fixes are released for the latest minor version of Herald.

| Version | Supported |
| ------- | --------- |
| 0.1.x   | ✅        |

## Reporting a vulnerability

**Please do not report security vulnerabilities through public GitHub issues.**

Report them privately via [GitHub Security Advisories](https://github.com/gopal-gautam/herald/security/advisories/new). Please include:

- a description of the issue and its impact
- steps to reproduce, or a proof of concept
- the affected version(s)

You can expect an acknowledgement within 72 hours. Once the issue is confirmed, we will work on a fix and coordinate a disclosure date with you. We are happy to credit reporters in the release notes.

## Hardening recommendations

- Run Herald behind a TLS-terminating reverse proxy. Tokens and Basic credentials must never travel over plain HTTP on untrusted networks.
- Set a strong `HERALD_ADMIN_PASSWORD`, or change the generated one right after the first start.
- Prefer `X-Herald-Key` or `Authorization` headers over the `?token=` query parameter, which may end up in proxy logs.
- Keep `--registration` disabled unless you intend to run a public instance.
- Rotate application tokens (`POST /application/{id}/token`) if they leak.
