# Medical Office

Desktop medical practice management application for macOS built with **Tauri v2**, **Rust (`sqlx` + SQLite)**, **Svelte 5**, **Tailwind CSS v4**, and **DaisyUI v5**.

## Features

- **Database Setup & Portability**: Create a fresh SQLite database (with 251 seeded countries), import an existing Rails `database.sqlite3` file, export a clean SQLite backup (`VACUUM INTO`), and switch between practitioner user accounts.
- **Office & Reference Data**: Configure practice details, practitioners (doctors, physiotherapists, osteopaths, legal guardians), treatment types with default prices, and bank accounts.
- **Patients & CSV Import**: Full CRUD, autocomplete finder, treatment/scan history, and Google Contacts UTF-16LE/UTF-8 CSV import with deduplication.
- **Medical Treatments & Payments**: Track treatments (`unpaid` / `paid`), record cash/check/card/transfer payments with automatic status recalculation, and generate printable payment listing PDFs opened in the macOS viewer.
- **Bank Deposits**: Atomic check and cash deposit creation linking `payment_bank_checks` and `payments` inside SQLite transactions, with printable bank deposit slip PDFs.
- **Document Scans**: Attach images (`jpg`, `jpeg`, `gif`, `png`) and PDFs to patients with automatic 100×100 aspect-fit thumbnails and macOS Quick Look / Preview integration.
- **Bilingual UI**: English and French interface (`src/lib/i18n.ts`).

## Prerequisites

- [mise](https://mise.jdx.dev/) (`mise install` installs `node`, `pnpm`, and `cargo-nextest` as pinned in `mise.toml`)
- [Rust](https://www.rust-lang.org/) stable toolchain (`rustfmt`, `clippy`, `rust-src` via `rust-toolchain.toml`)
- macOS Xcode Command Line Tools (for native Tauri/WebKit compilation)

## Quick Start

```bash
# Install pinned mise tools and frontend dependencies
mise install
pnpm install --frozen-lockfile

# Run the desktop app in development mode
mise run dev
```

## Common `mise` Tasks

| Task | Description |
| --- | --- |
| `mise run dev` | Run the desktop app in development mode (`pnpm tauri dev`) |
| `mise run verify` | Run `format:check`, `lint`, `check`, and `test` |
| `mise run verify:frontend` | Run frontend `format:check`, `lint`, `check`, and production Vite build |
| `mise run verify:rust` | Run Rust `format:check`, `lint`, `check`, and `cargo nextest` suite |
| `mise run format` | Format frontend (`oxfmt`) and Rust (`cargo fmt`) |
| `mise run format:check` | Verify formatting for frontend and Rust |
| `mise run lint` | Run `oxlint --deny-warnings` and `cargo clippy --workspace --all-targets -- -D warnings` |
| `mise run check` | Run `svelte-check` and `cargo check --workspace` |
| `mise run test` | Run Rust unit and integration tests via `cargo nextest` |
| `mise run test_coverage` | Generate LCOV coverage report (`lcov.info`) |
| `mise run build` | Build release `.app` and `.dmg` bundles (`pnpm tauri build`) |
| `mise run install` | Build and install `Medical Office.app` to `/Applications` (removes quarantine) |
| `mise run update` | Download and install the latest Universal macOS (`arm64` + `x86_64`) GitHub release to `/Applications` |
| `mise run reset_db` | Delete local SQLite database and `settings.json` from `~/Library/Application Support/fr.jousse.medical-office` |

## Releases

GitHub Releases distribute a single macOS Universal binary (`universal-apple-darwin`) supporting both Apple Silicon (`arm64`) and Intel (`x86_64`) Macs as `.dmg` and `.app.tar.gz` assets. Local `mise run build` builds for the host architecture; run `pnpm tauri build --target universal-apple-darwin` (with both `aarch64-apple-darwin` and `x86_64-apple-darwin` Rust targets installed) to build a Universal binary locally.

## Directory Structure

```text
medical-office/
├── .editorconfig               # Shared UTF-8, LF, and indentation rules
├── .npmrc                      # pnpm supply-chain policy (ignore-scripts=true)
├── .github/                    # CI, macOS build, release, sync-labels, Dependabot & PR template
├── Cargo.toml                  # Rust workspace root (members = ["src-tauri"], profiles, clippy lints)
├── Cargo.lock                  # Workspace lockfile
├── mise.toml                   # Unified task runner & tool pinning (node, pnpm, cargo-nextest)
├── package.json                # Frontend dependencies, packageManager, Oxc lint/format & Vite scripts
├── index.html                  # Vite SPA entry point
├── src/                        # Svelte 5 + TypeScript frontend
│   ├── App.svelte              # Hash-based router shell
│   ├── app.css                 # Tailwind v4, DaisyUI v5, and print styles
│   └── lib/
│       ├── api.ts              # Typed Tauri IPC & dialog wrappers
│       ├── state.svelte.ts     # Svelte 5 runes global app state & route parser
│       ├── i18n.ts             # EN/FR translations
│       ├── components/         # Reusable UI components
│       └── views/              # Feature views
├── src-tauri/                  # Tauri v2 Rust backend
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   ├── capabilities/           # Tauri v2 permissions
│   ├── src/
│   │   ├── lib.rs              # Tauri builder & command registration
│   │   ├── db.rs               # AppState, SQLite lifecycle, settings persistence
│   │   ├── models.rs           # Domain structs & Rails SQLite codecs
│   │   ├── pdf.rs              # A4 PDF 1.4 generator for slips & payment listings
│   │   ├── error.rs            # Structured validation & domain errors
│   │   ├── seed.rs             # SQLite schema & 251 seeded countries
│   │   └── commands/           # Domain IPC command modules
│   └── tests/
│       └── e2e_verification.rs # Full SQLite & workflow integration test
└── docs/
    ├── architecture.md         # Frontend/backend architecture overview
    └── database.md             # SQLite schema, legacy Rails codecs & storage paths
```

## License

Licensed under the [GNU General Public License v2.0](LICENSE).
