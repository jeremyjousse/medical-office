# Medical Office

Desktop medical practice management application for macOS built with **Tauri v2**, **Rust (`sqlx` + SQLite)**, **Svelte 5**, **Tailwind CSS v4**, and **DaisyUI v5**.

## Features

- **Database Setup & Portability**: Create a fresh SQLite database (with 251 seeded countries), import an existing Rails `database.sqlite3` file, export a clean SQLite backup (`VACUUM INTO`), and switch between practitioner user accounts.
- **Office & Reference Data**: Configure practice details, practitioners (doctors, physiotherapists, osteopaths, legal guardians), treatment types with default prices, and bank accounts.
- **Patients & CSV Import**: Full CRUD, autocomplete finder, treatment/scan history, and Google Contacts UTF-16LE/UTF-8 CSV import with deduplication.
- **Medical Treatments & Payments**: Track treatments (`unpaid` / `paid`), record cash/check/card/transfer payments with automatic status recalculation, generate printable payment listing PDFs opened in the macOS viewer, and prepare A4 PDF treatment invoices in Apple Mail drafts.
- **Bank Deposits**: Atomic check and cash deposit creation linking `payment_bank_checks` and `payments` inside SQLite transactions, with printable bank deposit slip PDFs.
- **Document Scans**: Attach images (`jpg`, `jpeg`, `gif`, `png`) and PDFs to patients with automatic 100×100 aspect-fit thumbnails and macOS Quick Look / Preview integration.
- **In-App Auto-Updates**: Non-blocking startup update check and manual "Check for Updates..." item in the native macOS app menu with download progress and restart confirmation (`tauri-plugin-updater`).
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
| `mise run verify` | Run `format:check`, `lint`, `check:frontend`, `test:scripts`, and `test` |
| `mise run verify:frontend` | Run frontend `format:check`, `lint`, `check`, `test:scripts`, and production Vite build |
| `mise run verify:rust` | Run Rust `format:check`, `lint`, and `cargo nextest` suite |
| `mise run format` | Format frontend (`oxfmt`) and Rust (`cargo fmt`) |
| `mise run format:check` | Verify formatting for frontend and Rust |
| `mise run lint` | Run `oxlint --deny-warnings` and `cargo clippy --workspace --all-targets --all-features -- -D warnings` |
| `mise run check` | Run `svelte-check --fail-on-warnings` and `cargo check --workspace --all-targets --all-features` |
| `mise run test:scripts` | Run `node --test` unit tests for `.github/scripts/` |
| `mise run test` | Run Rust unit and integration tests via `cargo nextest` |
| `mise run test_coverage` | Generate LCOV coverage report (`lcov.info`) |
| `mise run build` | Build release `.app` and `.dmg` bundles (`pnpm tauri build`) |
| `mise run keygen` | Generate a Minisign keypair for Tauri updater artifact signing (`~/.tauri/medical-office.key`) |
| `mise run install` | Build and install `Medical Office.app` to `/Applications` (removes quarantine) |
| `mise run update` | Download and install the latest Universal macOS (`arm64` + `x86_64`) GitHub release to `/Applications` |
| `mise run reset_db` | Delete local SQLite database and `settings.json` from `~/Library/Application Support/fr.jousse.medical-office` |

## Releases

GitHub Releases distribute a single macOS Universal binary (`universal-apple-darwin`) supporting both Apple Silicon (`arm64`) and Intel (`x86_64`) Macs as `.dmg` and `.app.tar.gz` assets. Local `mise run build` builds for the host architecture; run `pnpm tauri build --target universal-apple-darwin` (with both `aarch64-apple-darwin` and `x86_64-apple-darwin` Rust targets installed) to build a Universal binary locally.

### First-Install Gatekeeper Behavior (Ad-Hoc Signing)

Release builds use macOS ad-hoc code signing (`bundle.macOS.signingIdentity: "-"`) without an Apple Developer ID certificate or Apple notarization. On a fresh installation from a downloaded `.dmg` or `.app.tar.gz`, macOS Gatekeeper flags the app as coming from an unidentified developer:

- **GUI bypass**: Attempt to open the app once, then approve it in **System Settings → Privacy & Security → Open Anyway**.
- **CLI install/update**: `mise run install` and `mise run update` automatically strip the `com.apple.quarantine` extended attribute after copying `Medical Office.app` to `/Applications`.

Once installed and approved, in-app updates via `tauri-plugin-updater` verify Minisign signatures directly and replace the bundle in place.

### Updater Key Generation, Local `.env`, and CI Secrets

1. **Generate a Minisign keypair** (do not commit the private `.key` file or `.env`):

   ```bash
   mise run keygen
   ```

   This writes `~/.tauri/medical-office.key` (private key) and `~/.tauri/medical-office.key.pub` (public key). Put the public key contents into `plugins.updater.pubkey` in `src-tauri/tauri.conf.json`.

2. **Optional local `.env` setup** (only needed when producing signed updater artifacts locally):

   ```bash
   cp .env.sample .env
   ```

   Set `TAURI_SIGNING_PRIVATE_KEY` (file path or raw key contents) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (if set). `mise.toml` loads `.env` automatically with output redaction when present and skips it when absent, so `mise run build` and `mise run install` still succeed with `bundle.createUpdaterArtifacts: false` by default. To generate signed `.app.tar.gz` + `.app.tar.gz.sig` updater artifacts locally:

   ```bash
   mise exec -- pnpm tauri build --config '{"bundle":{"createUpdaterArtifacts":true}}'
   ```

3. **Configure GitHub Actions CI secrets** in **Settings → Secrets and variables → Actions**:
   - `TAURI_SIGNING_PRIVATE_KEY`: Contents of `~/.tauri/medical-office.key`.
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: Password entered during `mise run keygen` (omit or leave empty if no password was set).

   During releases, `.github/workflows/release.yml` detects releasable commits with `semantic-release`, builds and signs the Universal macOS bundle with `bundle.createUpdaterArtifacts: true`, packages assets and `latest.json` via `.github/scripts/package-release-assets.mjs`, and publishes the release via `@semantic-release/github`.

## Directory Structure

```text
medical-office/
├── .editorconfig               # Shared UTF-8, LF, and indentation rules
├── .npmrc                      # pnpm supply-chain policy (ignore-scripts=true)
├── .releaserc.json             # Automated semantic-release configuration
├── .github/                    # Reusable setup/verify, PR CI, macOS build, release scripts/workflows & templates
├── Cargo.toml                  # Rust workspace root (members = ["src-tauri"], profiles, clippy lints)
├── Cargo.lock                  # Workspace lockfile
├── mise.toml                   # Unified task runner & tool pinning (node, pnpm, cargo-nextest)
├── package.json                # Frontend dependencies, Oxc lint/format, script tests & Vite scripts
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
│   ├── Info.plist              # macOS bundle permissions (Apple Mail automation)
│   ├── tauri.conf.json
│   ├── capabilities/           # Tauri v2 permissions
│   ├── src/
│   │   ├── lib.rs              # Tauri builder & command registration
│   │   ├── menu.rs             # Native macOS menu bar, EN/FR sync & menu action events
│   │   ├── db.rs               # AppState, SQLite lifecycle, settings persistence
│   │   ├── models.rs           # Domain structs & Rails SQLite codecs
│   │   ├── pdf.rs              # A4 PDF 1.4 generator for slips, payment listings & invoices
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
