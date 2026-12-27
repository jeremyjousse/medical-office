# OpenCode Instructions — Medical Office

## Project Overview

**Medical Office** is a macOS desktop medical practice management application built with **Tauri v2**, **Rust (`sqlx` + SQLite)**, and a **Svelte 5 + TypeScript + Tailwind CSS v4 + DaisyUI v5** Vite SPA frontend.

It replaces the legacy Ruby on Rails 4.2 application while preserving full SQLite database compatibility (`database.sqlite3` import/export, Rails boolean `'t'`/`'f'` and timestamp encoding, and legacy CarrierWave-compatible `document_scans` storage).

---

## Architecture & Boundaries

See `docs/architecture.md` and `docs/database.md` for detailed diagrams and schema documentation.

### Frontend (`src/`)

- `src/App.svelte`: Top-level hash-router shell (`#/`, `#/setup`, `#/office/edit`, `#/patients`, `#/practitioners`, `#/medical_treatment_types`, `#/bank_accounts`, `#/medical_treatments`, `#/payments`, `#/bank_deposits`).
- `src/lib/api.ts`: Single IPC boundary wrapping `@tauri-apps/api/core` (`invoke`, `convertFileSrc`), `@tauri-apps/api/event` (`listen`), `@tauri-apps/api/app` (`getVersion`), `@tauri-apps/plugin-dialog` (`open`, `save`), `@tauri-apps/plugin-updater` (`check`), and `@tauri-apps/plugin-process` (`relaunch`), plus TypeScript DTOs and `parseApiError`.
- `src/lib/state.svelte.ts`: Svelte 5 runes singleton (`appState`) managing DB initialization state, hash routing, active user/office, filters, locale, flash messages, and in-app updater state.
- `src/lib/i18n.ts`: Bilingual EN/FR dictionary and error-code translator.
- `src/lib/components/`: Reusable UI components (`Navbar`, `Flash`, `Modal`, `MessageConfirmModal`, `UpdateModal`, `Pagination`, `SearchSelect`, `PatientAutocomplete`, `PatientPrescriptions`, `TreatmentForm`, `PaymentForm`).
- `src/lib/views/`: Feature views (`SetupDb`, `Home`, `OfficeEdit`, `PatientsList`, `PatientShow`, `PatientForm`, `PatientImport`, `Practitioners`, `TreatmentTypes`, `Treatments`, `TreatmentShow`, `Payments`, `PaymentListing`, `BankAccounts`, `BankDeposits`).

- **Frontend Rules:**
  - Components and views MUST NOT import `@tauri-apps/api`, `@tauri-apps/plugin-dialog`, `@tauri-apps/plugin-updater`, or `@tauri-apps/plugin-process` directly; route all IPC, dialog, and updater calls through `src/lib/api.ts`.
- Use Svelte 5 runes (`$state`, `$derived`, `$effect`, `$props`); keep `tsconfig.json` `"strict": true` clean with zero `any`.
- **Svelte 5 Native `class={[...]}`** (`frontend-best-practices` Rule 11): Prefer Svelte 5 native `class={[...]}` arrays over template-literal string concatenation for conditional classes in new or updated components.
- Keep all UI text localized in both English and French in `src/lib/i18n.ts`.

### Backend (`src-tauri/src/`)

- `src-tauri/src/lib.rs`: Tauri composition root (`tauri::Builder`, dialog/process/updater plugins, native menu setup/events, `AppState` setup, command handler registration).
- `src-tauri/src/menu.rs`: Native macOS menu bar (`App`, `File`, `Edit`, `View`, `Window`), `EN`/`FR` localization, `sync_native_menu` state sync, and `native-menu-action` event dispatch.
- `src-tauri/src/db.rs`: `AppState` (`SqlitePool` + `active_user_id` behind `RwLock`), SQLite schema validation, empty DB creation/seeding, import/export (`VACUUM INTO`), and `settings.json` persistence in `app_data_dir`.
- `src-tauri/src/models.rs` (+ `src-tauri/src/models/views.rs`): Domain structs, shared view/report DTOs, `RailsBool` / `RailsDecimal` SQLx codecs, integer-cents helpers, pagination, and date helpers.
- `src-tauri/src/pdf.rs` (+ `src-tauri/src/pdf/{builder,clinical_docs,reports}.rs`): A4 PDF 1.4 generator (`Helvetica` + `WinAnsiEncoding` + JPEG XObject signatures) for bank deposit slips, payment listings, treatment invoices, and prescriptions.
- `src-tauri/src/platform.rs`: Cross-cutting macOS OS helpers (default viewer `open`, Apple Mail draft and Apple Messages `osascript` automation, `mobile_phone` sanitization, temp PDF staging/viewer async dispatch).
- `src-tauri/Info.plist`: macOS bundle metadata (`NSAppleEventsUsageDescription` for Apple Mail and Apple Messages automation).
- `src-tauri/src/error.rs`: `AppError` (`Validation`, `Blocked`, `NotFound`, `Message`), `ValidationBuilder`, email/URL validators, and `escape_like_pattern`.
- `src-tauri/src/seed.rs`: `SCHEMA_SQL` and the 251 `COUNTRIES_SEED` rows.
- `src-tauri/src/commands.rs` (+ `src-tauri/src/commands/*.rs`): Domain command modules (`db_setup`, `office`, `practitioners`, `treatment_types`, `bank_accounts`, `patients`, `treatments`, `payments`, `bank_deposits`, `document_scans`, `prescriptions`) using Rust 2018+ sibling submodules where split.
- `src-tauri/src/test_support.rs` (`#[cfg(test)]`): Shared in-memory SQLite and DTO test fixtures.
- `src-tauri/tests/e2e_verification.rs`: End-to-end SQLite import, CRUD, transaction, and schema compatibility test suite.

**Backend Rules:**
- Always scope user-owned queries by `user_id` via `state.require_active_context().await`.
- Use bound SQLx parameters (`?`) and `escape_like_pattern` for `LIKE` queries; never interpolate user strings into SQL.
- Wrap multi-step mutations (payments + treatment status recalculation, bank deposits + check status updates, CSV batch import, atomic file upload + DB insert, treatment updates) in SQLite transactions; finalize old-file cleanup only after DB updates succeed.
- Enforce workspace lints (`Cargo.toml` `[workspace.lints]` with `unsafe_code = "forbid"`, `clippy::pedantic`, and `unwrap_used` / `expect_used` / `panic` / `dbg_macro` / `await_holding_lock` denied in production, paired with `clippy.toml` test exemptions and `rustfmt.toml`). Never use `.unwrap()`, `.expect()`, `panic!()`, or `unreachable!()` in production code; use `AppError::validation_single` and UTF-8-safe `.get(..n)` slicing.
- Offload blocking `std::fs` and `std::process::Command` operations via `tauri::async_runtime::spawn_blocking`, and drop `AppState::pool` / `RwLock` guards (e.g., via `require_pool()`) before any `.await`.
- Annotate all inbound `*Input` and `*Filter` structs with `#[serde(deny_unknown_fields)]`.
- Keep the module dependency graph strictly acyclic (`commands -> pdf -> models`, `commands -> platform -> {pdf, models, error}`), verified via `deslop-please --lang rust`.
- **Data-Carrying Domain Enums** (`rust-best-practices` Rule 11): Model variant-specific domain rules with data-carrying Rust enums (e.g., `PrescriptionSpec`) at validation boundaries rather than parallel optional fields.
- **Validated Newtypes** (`rust-best-practices` Rule 11): Wrap validated domain handles with newtypes (e.g., `SanitizedMobilePhone`) so unvalidated `String` values cannot be passed or transposed at transport boundaries.

### Synchronization & Tooling Baseline

- **Project Synchronization Gate**: `src-tauri/gen/` Tauri capability manifests and schemas are regenerated automatically by `tauri-build` during `cargo check` / `pnpm tauri build`.
- **Editor & Supply-Chain Hygiene**: `.editorconfig` enforces UTF-8/LF/indentation; `.npmrc` sets `ignore-scripts=true` (with explicit `allowBuilds` in `pnpm-workspace.yaml`); `package.json` pins `packageManager`; `.oxlintrc.json` enforces `typescript/no-explicit-any`; `mise.toml` enforces `CARGO_BUILD_WARNINGS = "deny"` and routes `lint:rust`, `check:rust`, and `test` through `--profile "${CARGO_PROFILE:-dev}"` (`ci` profile uses `opt-level = 0` on dependencies; `dev` uses `opt-level = 2` on dependencies; `release` uses `lto = "thin"`, `strip = "symbols"`, `codegen-units = 1` on `medical-office`, and `codegen-units = 16` on dependencies).

---

## Quality Commands

Run all checks through `rtk` for compact output (`mise.toml` pins `node`, `pnpm`, and `cargo-nextest`):

```bash
# Unified verification (format:check + lint + check:frontend + test:scripts + test)
rtk mise run verify
rtk mise run verify:frontend # format:check:frontend + lint:frontend + check:frontend + test:scripts + build:frontend (CI frontend job)
rtk mise run verify:rust     # format:check:rust + lint:rust + test

# Individual mise tasks
rtk mise run format:check    # oxfmt --check + cargo fmt --check
rtk mise run format          # oxfmt --write + cargo fmt
rtk mise run lint            # oxlint --deny-warnings + cargo clippy --workspace --all-targets --all-features + deslop-please
rtk mise run lint:arch       # deslop-please --lang rust
rtk mise run check           # svelte-check --fail-on-warnings + cargo check --workspace --all-targets --all-features
rtk mise run test:scripts    # node --test .github/scripts/*.test.mjs
rtk mise run test            # cargo nextest run --workspace --all-targets --all-features
rtk mise run test_coverage   # cargo llvm-cov nextest --workspace --lcov --output-path lcov.info

# App run & macOS bundle
rtk mise run dev             # pnpm tauri dev
rtk mise run build           # pnpm tauri build
rtk mise run keygen          # Generate Minisign keypair (~/.tauri/medical-office.key) for updater signing
rtk mise run install         # Build and copy Medical Office.app to /Applications
rtk mise run reset_db        # Remove local SQLite DB & settings.json
```

---

## RTK & SDLC Workflow Rules

- Route supported CLI commands (`git`, `cargo`, `pnpm`, `mise`, `rg`, `gh`) through `rtk`. Project-local filters live in `.rtk/filters.toml` (validate with `rtk verify`). See `@RTK.md`.
- Follow the 5-stage SDLC framework (`sdlc-framework.instructions.md`) and minimalist engineering standards (`minimalist-engineering.instructions.md`):
  1. **Refinement**: Issue must have `Status: To do :computer:`, English title/body, and `## context`, `## Tasks & scope`, `## Out of Scope`.
  2. **Branch Isolation**: Never work directly on `main`; await user confirmation before creating `feat|fix|chore|refactor/<id>-<desc>`.
  3. **Implementation**: Stay strictly within `## Tasks & scope`; honor `## Out of Scope`.
  4. **Verification Gate**: Run `rtk mise run verify`; never commit without explicit user approval.
  5. **PR & Merge Gate**: Never run `gh pr merge`.
- **Living Documentation Sync**: Update `AGENTS.md`, `README.md`, and `docs/*.md` whenever changes alter architecture, directory layout, `mise` tasks, database schema, or public IPC contracts (pure internal bugfixes/refactors/tests with unchanged contracts are exempt).

@RTK.md
