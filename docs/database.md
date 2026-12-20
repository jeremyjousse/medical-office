# Database & Local Storage

Medical Office uses **SQLite** via `sqlx` (`0.9`) and preserves full schema and value-encoding compatibility with the legacy Ruby on Rails 4.2 `database.sqlite3` format.

## Storage Locations (macOS)

All runtime state is stored in Tauri's `app_data_dir()` for bundle identifier `fr.jousse.medical-office`:

```text
~/Library/Application Support/fr.jousse.medical-office/
├── database.sqlite3                          # Active SQLite database
├── settings.json                             # { "db_path": "...", "active_user_id": 1 }
├── uploads/document_scan/file/<scan_id>/     # Document scans & thumb_<filename> thumbnails
└── uploads/office_signature/<office_id>/     # Uploaded practitioner signature (PNG/JPEG)
```

Reset local database state anytime with:

```bash
mise run reset_db
```

## Schema Tables

Defined in `src-tauri/src/seed.rs` (`SCHEMA_SQL`) and validated on import by `REQUIRED_TABLES` in `src-tauri/src/db.rs`:

| Table | Purpose |
| --- | --- |
| `users` | Practitioner login/workspace accounts linked to `office_id` |
| `offices` | Practice profile, practitioner identity (`practitioner_*`, `adeli_number`, `rpps_number`), and `signature_file` |
| `countries` | 251 ISO country reference records (`COUNTRIES_SEED`) |
| `practitioners` | Doctors, physical therapists, osteopaths, and legal guardians (`speciality_id`) |
| `patients` | Patient records, medical flags (`diabetic`, `universal_healthcare_coverage`, `long_duration_disease`), `pod_grade` (`1`–`3`), and linked practitioner IDs |
| `medical_treatment_types` | Treatment catalog with default prices |
| `medical_treatments` | Patient treatments with `date`, `location_id`, `price`, and `status` (`0` = unpaid, `1` = paid) |
| `payments` | Payments linked to `medical_treatment_id` and optionally `bank_deposit_id` (`payment_type` 1–4) |
| `payment_bank_checks` | Check metadata (`account_owner`, `bank_name`, `check_number`, `amount`, `status`) linked to `payment_id` and `bank_deposit_id` |
| `bank_accounts` | Practice bank accounts and running `bank_check_deposit_number` |
| `bank_deposits` | Bank deposit batches (`deposit_type`, `number`, `amount`, `deposit_date`, `bank_account_id`) |
| `document_scans` | Attached patient files (`file`, `title`, `patient_id`) |
| `prescriptions` | Patient orthopedic insole and POD gradation prescription records (`prescription_type`, `date`, `pod_grade`, `care_location`, `annual_sessions`) |

## Legacy Rails 4.2 SQLite Compatibility

Implemented in `src-tauri/src/models.rs`:

- **`RailsBool`**: Decodes SQLite integers (`1`/`0`), floats, and strings (`'t'`/`'f'`, `'true'`/`'false'`, `'1'`/`'0'`), and encodes booleans as `'t'` / `'f'`.
- **`RailsDecimal`**: Decodes SQLite `REAL`, `INTEGER`, and `TEXT` numeric columns into `f64`, with integer-cent helpers (`to_cents` / `from_cents`) used for payment sum and deposit totals to avoid floating-point drift.
- **Timestamps**: `now_rails_timestamp()` writes UTC timestamps in Rails `%Y-%m-%d %H:%M:%S%.6f` format.

## Import & Export

- **Import (`import_sqlite_db`)**: Validates all 12 `REQUIRED_TABLES` in read-only mode before copying the file to `app_data_dir/database.sqlite3` (clearing any `-wal`, `-shm`, `-journal` sidecars), applying non-destructive column/table migrations (`ensure_app_schema_migrations`), and resolving the active user/office.
- **Export (`export_sqlite_db`)**: Uses SQLite `VACUUM INTO ?` to write a consistent standalone snapshot to the user-selected destination path.
