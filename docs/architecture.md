# Architecture Overview

Medical Office is a single-window macOS desktop application built on **Tauri v2**, pairing a **Svelte 5 + TypeScript** Vite SPA with a **Rust + SQLx SQLite** backend.

## High-Level Data Flow

```text
Svelte Views & Components (src/lib/views/, src/lib/components/)
  │  reads/mutates reactive state (src/lib/state.svelte.ts)
  ▼
IPC Client Boundary (src/lib/api.ts)
  │  invoke() / listen() / convertFileSrc() / plugin-dialog / plugin-updater / plugin-process
  ▼
Tauri Command Handlers (src-tauri/src/commands/*.rs)
  │  validates inputs (error.rs), resolves active user/office (db.rs)
  ▼
SQLite Pool + Local Filesystem (AppState in src-tauri/src/db.rs)
  │  ~/Library/Application Support/fr.jousse.medical-office/
  │  ├── database.sqlite3
  │  ├── settings.json
  │  └── uploads/document_scan/file/<id>/...
```

## Frontend (`src/`)

- **Hash Routing (`src/lib/state.svelte.ts` + `src/App.svelte`)**: Client-side hash navigation (`#/`, `#/setup`, `#/patients`, `#/medical_treatments`, `#/payments`, `#/bank_deposits`, etc.) with filter state preserved per section.
- **IPC Boundary (`src/lib/api.ts`)**: All Tauri `invoke` calls, native menu event listeners (`listen`), file-picker dialogs (`@tauri-apps/plugin-dialog`), asset URL conversions (`convertFileSrc`), and updater/relaunch calls (`@tauri-apps/plugin-updater`, `@tauri-apps/plugin-process`) are centralized here so views remain decoupled from `@tauri-apps/*`.
- **Styling & Print (`src/app.css`)**: Uses Tailwind CSS v4 + DaisyUI v5, with `@media print` rules hiding navigation/chrome for printable payment listings.
- **Localization (`src/lib/i18n.ts`)**: Supports English (`en`) and French (`fr`), persisted in `localStorage` under `medical-office.locale`.

## Backend (`src-tauri/src/`)

- **Composition Root (`lib.rs`)**: Registers `tauri_plugin_dialog`, `tauri_plugin_process`, and `tauri_plugin_updater`, initializes `AppState` with `app.path().app_data_dir()`, restores saved settings if present, sets up the native macOS menu bar (`menu.rs`), and exposes all Tauri commands.
- **Native Menu (`menu.rs`)**: Builds the macOS menu bar (`App`, `File`, `Edit`, `View`, `Window`), synchronizes `EN`/`FR` labels and DB menu availability via `sync_native_menu`, and emits `native-menu-action` events for update checks and DB import/export.
- **State & Lifecycle (`db.rs`)**: `AppState` holds `RwLock<Option<SqlitePool>>` and `RwLock<Option<i64>>` (`active_user_id`). Every user-scoped command resolves `(pool, user, office)` via `require_active_context()`.
- **Domain Commands (`commands/`)**:
  - `db_setup.rs`: DB status, create empty DB, import/export SQLite DB, user listing and switching.
  - `office.rs`: Home unpaid count summary, countries list, office/practitioner profile read/update, and `PNG`/`JPEG` signature upload/removal.
  - `practitioners.rs`, `treatment_types.rs`, `bank_accounts.rs`: Paginated/filtered reference CRUD.
  - `patients.rs`: CRUD, `pod_grade` (`1`–`3`) validation, autocomplete finder, delete guards, and Google Contacts CSV import (`encoding_rs` UTF-16LE/UTF-8 + `csv` crate).
  - `treatments.rs`: Treatment CRUD, price lookup (`price_finder`), automatic `paid`/`unpaid` status management, and invoice PDF delivery via Apple Mail (`send_treatment_invoice_mail`) or Apple Messages (`prepare_treatment_invoice_message`, `send_treatment_invoice_message`).
  - `payments.rs`: Payment CRUD with check sub-records (`payment_bank_checks`), sum-rule validation (`sum(payments) <= treatment.price`), grouped daily payment listing, and PDF export (`open_payment_listing_pdf`).
  - `bank_deposits.rs`: Atomic check/cash deposit creation and deletion inside SQLite transactions, plus deposit slip PDF export (`open_bank_deposit_pdf`).
  - `document_scans.rs`: Extension-allowlisted (`jpg`, `jpeg`, `gif`, `png`, `pdf`) scan ingestion, 100×100 aspect-fit thumbnail generation (`image` crate), and native macOS viewer launch (`open`).
  - `prescriptions.rs`: Patient orthopedic insole and POD gradation prescription CRUD, `pod_grade` guard, on-the-fly macOS Preview opening, Apple Mail draft attachment (`send_prescription_mail`), and Apple Messages delivery (`prepare_prescription_message`, `send_prescription_message`).
- **PDF Generation (`pdf.rs`)**: Pure-Rust A4 PDF 1.4 builder (`Helvetica` + `WinAnsiEncoding` + JPEG XObject signature embedding) producing temporary `.pdf` files for bank deposit slips, payment listings, treatment invoices, and prescriptions.
- **Validation & Errors (`error.rs`)**: Structured `AppError` (`Validation`, `Blocked`, `NotFound`, `Message`) mapped to localized messages in `src/lib/api.ts`.
