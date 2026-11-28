---
applyTo: 'src/**/*.{svelte,ts}'
---

# Svelte 5 & TypeScript Development Guidelines

Guidelines for maintaining and extending the Svelte 5 + Vite SPA frontend of **Medical Office** (`src/`).

## 1. Structure (`src/`)

- `App.svelte`: Top-level hash-router shell (`#/`, `#/setup`, `#/patients`, `#/medical_treatments`, `#/payments`, `#/bank_deposits`, etc.).
- `app.css`: Tailwind CSS v4 + DaisyUI v5 setup and print stylesheet rules (`@media print` for printable payment listings).
- `lib/api.ts`: Typed Tauri IPC client (`invoke` and `@tauri-apps/plugin-dialog` wrappers), TypeScript DTOs/interfaces, and localized error parser (`parseApiError`).
- `lib/state.svelte.ts`: Reactive application state (`appState` singleton built with Svelte 5 `$state` / `$derived` runes), hash route parsing, filter state defaults, flash notifications, and locale management.
- `lib/i18n.ts`: EN/FR translations, localized error codes, and formatting helpers.
- `lib/components/`: Reusable UI components (`Navbar`, `Flash`, `Modal`, `Pagination`, `SearchSelect`, `PatientAutocomplete`, `TreatmentForm`, `PaymentForm`).
- `lib/views/`: Domain views (`SetupDb`, `Home`, `OfficeEdit`, `PatientsList`, `PatientShow`, `PatientForm`, `PatientImport`, `Practitioners`, `TreatmentTypes`, `Treatments`, `TreatmentShow`, `Payments`, `PaymentListing`, `BankAccounts`, `BankDeposits`).

## 2. Frontend Boundaries & Svelte 5 Runes

- **No Direct Tauri IPC in Views/Components**: Components and views must NEVER import `@tauri-apps/api` or `@tauri-apps/plugin-dialog` directly; route all backend calls and file dialogs through `src/lib/api.ts`.
- **Svelte 5 Runes**: Use `$state`, `$derived`, `$effect`, and `$props` instead of legacy Svelte 4 stores or `export let`.
- **i18n & Print Support**: Keep all UI labels localized in both English and French in `src/lib/i18n.ts`, and preserve `.no-print` / print stylesheet compatibility on printable views (`PaymentListing`).
- **Strict TypeScript**: `tsconfig.json` enforces `"strict": true`. Keep `src/lib/api.ts` interfaces aligned with Rust `models.rs` and `commands/*.rs` structs; avoid `any`.

## 3. Quality & Tooling

- Format with `rtk pnpm format` (`oxfmt`, 2-space indentation, single quotes, Tailwind class sorting, Svelte support).
- Check formatting with `rtk pnpm format:check`.
- Lint with `rtk pnpm lint` (`oxlint --deny-warnings`).
- Typecheck with `rtk pnpm check` (`svelte-check --tsconfig ./tsconfig.json`).
