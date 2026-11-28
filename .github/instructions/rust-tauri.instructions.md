---
applyTo: '**/*.rs'
---

# Rust and Tauri Development Guidelines

Guidelines for maintaining and extending the Rust/Tauri v2 backend of **Medical Office** (`src-tauri/`).

## 1. Crate Structure (`src-tauri/src/`)

- `lib.rs`: Tauri composition root (`tauri::Builder`, plugin registration, `AppState` initialization, command registration). Keep free of business logic.
- `db.rs`: `AppState` (`SqlitePool` + active `user_id` under `tauri::async_runtime::RwLock`), SQLite lifecycle (create empty DB, import/export, schema validation, `settings.json` persistence, user/office resolution).
- `models.rs`: Serializable domain structs, input payloads, filter structs, `RailsBool` / `RailsDecimal` SQLx adapters for legacy Rails 4.2 SQLite compatibility, and cents/date/CSV/titlecase helpers.
- `error.rs`: Structured `AppError` (`Validation`, `Blocked`, `NotFound`, `Message`), `ValidationBuilder`, email/URL validators, and SQL `LIKE` escaping.
- `seed.rs`: `SCHEMA_SQL` matching the legacy Rails schema and the 251 `COUNTRIES_SEED` entries.
- `commands/*.rs`: Tauri IPC command handlers grouped by domain (`db_setup`, `office`, `practitioners`, `treatment_types`, `bank_accounts`, `patients`, `treatments`, `payments`, `bank_deposits`, `document_scans`).

## 2. Tauri Commands & State

- Keep every command `async` and return `Result<T, AppError>` (or `Result<T, String>` where existing setup commands do) so errors serialize cleanly across the IPC bridge.
- Always scope queries by `user_id` via `state.require_active_context().await` (except global reference tables like `countries` and setup endpoints).
- Use `sqlx::query` / `sqlx::query_as` with bound parameters (`?`) — never interpolate user input into SQL strings. Escape `LIKE` patterns with `error::escape_like_pattern`.
- Wrap multi-step state mutations (e.g., creating/deleting bank deposits, resetting payment check statuses, CSV patient import, creating/updating payments and recalculating treatment payment status) in explicit SQLite transactions (`pool.begin().await`).

## 3. Error Handling & Rails Compatibility

- Avoid `.unwrap()` and `.expect()` in production command handlers; propagate errors cleanly with `?` or structured `AppError`.
- Preserve Rails 4.2 SQLite compatibility via `RailsBool` (`'t'`/`'f'`, `1`/`0`), `RailsDecimal` (cents arithmetic using `i64` where totals are computed to avoid float drift), and `now_rails_timestamp()`.
- Preserve security and filesystem boundaries (e.g., `document_scans` extension allowlists, aspect-fit thumbnail generation, and safe path resolution inside `app_data_dir`).

## 4. Quality & Verification

- Format with `rtk cargo fmt` (checked with `rtk cargo fmt --check`).
- Lint with `rtk cargo clippy --workspace --all-targets -- -D warnings`.
- Run all unit and integration tests with `rtk mise run test` (`cargo nextest run --workspace`) or `rtk cargo test --workspace`.
