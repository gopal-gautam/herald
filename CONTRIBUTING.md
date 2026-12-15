# Contributing to Herald

Thanks for your interest in improving Herald! Bug reports, feature ideas, documentation fixes and code are all welcome.

## Getting started

1. Install a recent stable Rust toolchain from [rustup.rs](https://rustup.rs) (minimum supported version: 1.88).
2. Fork and clone the repository.
3. Run the server locally:

   ```bash
   cargo run -- serve --database dev.db --admin-password devpassword
   ```

4. Open <http://localhost:8080>.

## Before you open a pull request

Run the same checks as CI:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Please also:

- Add or update tests for behavior changes. HTTP behavior is covered in `tests/api.rs`, streaming in `tests/stream.rs`.
- Update `README.md` / `docs/API.md` when you change the API or configuration.
- Add an entry under **Unreleased** in `CHANGELOG.md`.
- Keep pull requests focused. One logical change per PR is easiest to review.

## Database migrations

Schema changes go in a new file under `migrations/` (e.g. `0002_add_x.sql`). Never edit a migration that has already been released.

## Commit messages

Use short, imperative subjects (e.g. `Add per-app webhook forwarding`). Reference issues with `Fixes #123` where relevant.

## Reporting bugs

Open an issue using the bug report template. Include:

- your Herald version (`herald --version`)
- your OS / deployment method
- the steps to reproduce

For security issues, follow [SECURITY.md](SECURITY.md) instead.

## Code of Conduct

By participating you agree to abide by the [Code of Conduct](CODE_OF_CONDUCT.md).
