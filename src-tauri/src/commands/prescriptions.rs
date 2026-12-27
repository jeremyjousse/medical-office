use crate::commands::office::load_office_signature_async;
use crate::commands::patients::get_patient_inner;
use crate::db::AppState;
use crate::error::{AppError, ValidationBuilder};
use crate::models::{normalize_rails_date, now_rails_timestamp, Office, PatientView, Prescription};
use crate::pdf::{
    build_prescription_pdf, format_slip_date, PdfLocale, PdfSignatureImage, PrescriptionPdfData,
};
use crate::platform::{
    build_patient_mail_envelope, build_patient_message_body, open_temp_pdf_in_viewer,
    patient_full_name, require_patient_mobile_phone, resolve_message_body, send_pdf_apple_message,
    send_pdf_mail_draft, PreparedMessagePreview, SanitizedMobilePhone,
};
use serde::Deserialize;
use sqlx::SqlitePool;
use tauri::State;

pub const PRESCRIPTION_TYPE_INSOLES: &str = "orthopedic_insoles";
pub const PRESCRIPTION_TYPE_POD_GRADATION: &str = "pod_gradation";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CareLocation {
    Domicile,
    Cabinet,
}

impl CareLocation {
    fn as_str(self) -> &'static str {
        match self {
            Self::Domicile => "DOMICILE",
            Self::Cabinet => "CABINET",
        }
    }

    fn parse(raw: Option<&str>) -> Option<Self> {
        let trimmed = raw
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("DOMICILE");
        if trimmed.eq_ignore_ascii_case("DOMICILE") {
            Some(Self::Domicile)
        } else if trimmed.eq_ignore_ascii_case("CABINET") {
            Some(Self::Cabinet)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrescriptionSpec {
    OrthopedicInsoles,
    PodGradation {
        grade: i64,
        care_location: CareLocation,
        annual_sessions: i64,
    },
}

impl PrescriptionSpec {
    fn db_type(self) -> &'static str {
        match self {
            Self::OrthopedicInsoles => PRESCRIPTION_TYPE_INSOLES,
            Self::PodGradation { .. } => PRESCRIPTION_TYPE_POD_GRADATION,
        }
    }

    fn db_columns(self) -> (Option<i64>, Option<&'static str>, Option<i64>) {
        match self {
            Self::OrthopedicInsoles => (None, None, None),
            Self::PodGradation {
                grade,
                care_location,
                annual_sessions,
            } => (
                Some(grade),
                Some(care_location.as_str()),
                Some(annual_sessions),
            ),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreatePrescriptionInput {
    pub patient_id: i64,
    pub prescription_type: String,
    pub date: String,
    #[serde(default)]
    pub care_location: Option<String>,
    #[serde(default)]
    pub annual_sessions: Option<i64>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PreparedPrescriptionMail {
    pub recipient_email: String,
    pub subject: String,
    pub body: String,
    pub pdf_bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct PreparedPrescriptionMessage {
    pub recipient_phone: SanitizedMobilePhone,
    pub attachment_name: String,
    pub body: String,
    pub pdf_bytes: Vec<u8>,
}

#[tauri::command]
pub async fn list_prescriptions(
    patient_id: i64,
    state: State<'_, AppState>,
) -> Result<Vec<Prescription>, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    list_prescriptions_inner(&pool, user.id, patient_id).await
}

#[tauri::command]
pub async fn create_prescription(
    input: CreatePrescriptionInput,
    state: State<'_, AppState>,
) -> Result<Prescription, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    create_prescription_inner(&pool, user.id, input).await
}

#[tauri::command]
pub async fn delete_prescription(id: i64, state: State<'_, AppState>) -> Result<(), AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    delete_prescription_inner(&pool, user.id, id).await
}

#[tauri::command]
pub async fn open_prescription_pdf(
    id: i64,
    locale: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let (pool, user, office) = state.require_active_context().await?;
    let pdf_locale = PdfLocale::from_opt(locale.as_deref());
    let signature = load_office_signature_async(&state.app_data_dir, &office).await?;

    let bytes =
        prepare_prescription_pdf_inner(&pool, user.id, office, id, pdf_locale, signature).await?;
    open_temp_pdf_in_viewer(format!("prescription-{id}"), bytes).await
}

#[tauri::command]
pub async fn send_prescription_mail(
    id: i64,
    locale: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let (pool, user, office) = state.require_active_context().await?;
    let pdf_locale = PdfLocale::from_opt(locale.as_deref());
    let signature = load_office_signature_async(&state.app_data_dir, &office).await?;

    let prepared =
        prepare_prescription_mail_inner(&pool, user.id, office, id, pdf_locale, signature).await?;
    send_pdf_mail_draft(
        format!("prescription-{id}"),
        prepared.recipient_email,
        prepared.subject,
        prepared.body,
        prepared.pdf_bytes,
    )
    .await
}

#[tauri::command]
pub async fn prepare_prescription_message(
    id: i64,
    locale: Option<String>,
    state: State<'_, AppState>,
) -> Result<PreparedMessagePreview, AppError> {
    let (pool, user, office) = state.require_active_context().await?;
    let pdf_locale = PdfLocale::from_opt(locale.as_deref());

    prepare_prescription_message_preview_inner(&pool, user.id, office, id, pdf_locale).await
}

#[tauri::command]
pub async fn send_prescription_message(
    id: i64,
    locale: Option<String>,
    message_body: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let (pool, user, office) = state.require_active_context().await?;
    let pdf_locale = PdfLocale::from_opt(locale.as_deref());
    let signature = load_office_signature_async(&state.app_data_dir, &office).await?;

    let prepared = prepare_prescription_message_inner(
        &pool,
        user.id,
        office,
        id,
        pdf_locale,
        signature,
        message_body.as_deref(),
    )
    .await?;
    send_pdf_apple_message(
        format!("prescription-{id}"),
        prepared.attachment_name,
        prepared.recipient_phone,
        prepared.body,
        prepared.pdf_bytes,
    )
    .await
}

const LIST_PRESCRIPTIONS_SQL: &str = "SELECT id, user_id, patient_id, prescription_type, date, pod_grade, care_location, annual_sessions, note, created_at, updated_at FROM prescriptions WHERE patient_id = ? AND user_id = ? ORDER BY date DESC, id DESC";
const GET_PRESCRIPTION_SQL: &str = "SELECT id, user_id, patient_id, prescription_type, date, pod_grade, care_location, annual_sessions, note, created_at, updated_at FROM prescriptions WHERE id = ? AND user_id = ?";

pub async fn list_prescriptions_inner(
    pool: &SqlitePool,
    user_id: i64,
    patient_id: i64,
) -> Result<Vec<Prescription>, AppError> {
    let _patient = get_patient_inner(pool, user_id, patient_id).await?;
    sqlx::query_as::<_, Prescription>(LIST_PRESCRIPTIONS_SQL)
        .bind(patient_id)
        .bind(user_id)
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to list prescriptions: {e}")))
}

pub async fn get_prescription_inner(
    pool: &SqlitePool,
    user_id: i64,
    id: i64,
) -> Result<Prescription, AppError> {
    sqlx::query_as::<_, Prescription>(GET_PRESCRIPTION_SQL)
        .bind(id)
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to load prescription {id}: {e}")))?
        .ok_or_else(|| AppError::not_found(format!("Prescription {id} not found.")))
}

fn default_sessions_for_grade(grade: i64) -> i64 {
    match grade {
        3 => 8,
        2 => 5,
        _ => 4,
    }
}

pub async fn create_prescription_inner(
    pool: &SqlitePool,
    user_id: i64,
    input: CreatePrescriptionInput,
) -> Result<Prescription, AppError> {
    let patient = get_patient_inner(pool, user_id, input.patient_id).await?;
    let mut v = ValidationBuilder::new();

    let ptype = input.prescription_type.trim().to_string();
    if ptype != PRESCRIPTION_TYPE_INSOLES && ptype != PRESCRIPTION_TYPE_POD_GRADATION {
        v.push(
            "prescription_type",
            "invalid_prescription_type",
            "prescription_type must be orthopedic_insoles or pod_gradation.",
        );
    }

    let date = if input.date.trim().is_empty() {
        v.push("date", "required", "date is required.");
        String::new()
    } else if let Some(norm) = normalize_rails_date(&input.date) {
        norm
    } else {
        v.push(
            "date",
            "invalid_date",
            "date must be a valid YYYY-MM-DD date.",
        );
        String::new()
    };

    let note = v.optional_max_len("note", input.note.as_deref(), 2000);

    let spec = if ptype == PRESCRIPTION_TYPE_POD_GRADATION {
        let Some(grade @ 1..=3) = patient.pod_grade else {
            v.finish()?;
            return Err(AppError::blocked(
                "patient_pod_grade_required",
                "Cannot create a POD gradation prescription because the patient does not have a POD grade (1, 2, or 3).",
            ));
        };

        let care_location = if let Some(loc) = CareLocation::parse(input.care_location.as_deref()) {
            loc
        } else {
            v.push(
                "care_location",
                "invalid_care_location",
                "care_location must be DOMICILE or CABINET.",
            );
            CareLocation::Domicile
        };

        let annual_sessions = match input.annual_sessions {
            None => default_sessions_for_grade(grade),
            Some(n) if (1..=50).contains(&n) => n,
            Some(_) => {
                v.push(
                    "annual_sessions",
                    "invalid_annual_sessions",
                    "annual_sessions must be between 1 and 50.",
                );
                default_sessions_for_grade(grade)
            }
        };

        PrescriptionSpec::PodGradation {
            grade,
            care_location,
            annual_sessions,
        }
    } else {
        PrescriptionSpec::OrthopedicInsoles
    };

    v.finish()?;

    let (pod_grade, care_location, annual_sessions) = spec.db_columns();
    let now = now_rails_timestamp();
    let res = sqlx::query(
        "INSERT INTO prescriptions (user_id, patient_id, prescription_type, date, pod_grade, care_location, annual_sessions, note, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(patient.id)
    .bind(spec.db_type())
    .bind(&date)
    .bind(pod_grade)
    .bind(care_location)
    .bind(annual_sessions)
    .bind(&note)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .map_err(|e| AppError::message(format!("Failed to create prescription: {e}")))?;

    get_prescription_inner(pool, user_id, res.last_insert_rowid()).await
}

pub async fn delete_prescription_inner(
    pool: &SqlitePool,
    user_id: i64,
    id: i64,
) -> Result<(), AppError> {
    let _existing = get_prescription_inner(pool, user_id, id).await?;
    sqlx::query("DELETE FROM prescriptions WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(user_id)
        .execute(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to delete prescription {id}: {e}")))?;
    Ok(())
}

pub async fn prepare_prescription_pdf_inner(
    pool: &SqlitePool,
    user_id: i64,
    office: Office,
    id: i64,
    locale: PdfLocale,
    signature: Option<PdfSignatureImage>,
) -> Result<Vec<u8>, AppError> {
    let prescription = get_prescription_inner(pool, user_id, id).await?;
    let patient = get_patient_inner(pool, user_id, prescription.patient_id).await?;
    let data = PrescriptionPdfData {
        office,
        patient,
        prescription,
        signature,
    };
    Ok(build_prescription_pdf(&data, locale))
}

struct PrescriptionMessageContext {
    office: Office,
    patient: PatientView,
    prescription: Prescription,
    rx_label: &'static str,
    formatted_date: String,
    subject: String,
    attachment_name: String,
}

async fn load_prescription_message_context(
    pool: &SqlitePool,
    user_id: i64,
    office: Office,
    id: i64,
    locale: PdfLocale,
) -> Result<PrescriptionMessageContext, AppError> {
    let prescription = get_prescription_inner(pool, user_id, id).await?;
    let patient = get_patient_inner(pool, user_id, prescription.patient_id).await?;

    let rx_label = match (locale, prescription.prescription_type.as_str()) {
        (PdfLocale::Fr, PRESCRIPTION_TYPE_POD_GRADATION) => "Ordonnance POD",
        (PdfLocale::Fr, _) => "Ordonnance semelles orthopédiques",
        (PdfLocale::En, PRESCRIPTION_TYPE_POD_GRADATION) => "POD gradation prescription",
        (PdfLocale::En, _) => "Orthopedic insoles prescription",
    };

    let formatted_date = format_slip_date(Some(&prescription.date), locale);
    let subject = match (locale, formatted_date.is_empty()) {
        (PdfLocale::Fr, true) => format!("Ordonnance n° {id} — {rx_label}"),
        (PdfLocale::Fr, false) => format!("Ordonnance n° {id} — {rx_label} ({formatted_date})"),
        (PdfLocale::En, true) => format!("Prescription #{id} — {rx_label}"),
        (PdfLocale::En, false) => format!("Prescription #{id} — {rx_label} ({formatted_date})"),
    };
    let attachment_name = match locale {
        PdfLocale::Fr => format!("ordonnance-{id}.pdf"),
        PdfLocale::En => format!("prescription-{id}.pdf"),
    };

    Ok(PrescriptionMessageContext {
        office,
        patient,
        prescription,
        rx_label,
        formatted_date,
        subject,
        attachment_name,
    })
}

fn build_prescription_intro(locale: PdfLocale, rx_label: &str, formatted_date: &str) -> String {
    match (locale, formatted_date.is_empty()) {
        (PdfLocale::Fr, true) => format!("Veuillez trouver ci-joint votre {rx_label}."),
        (PdfLocale::Fr, false) => {
            format!("Veuillez trouver ci-joint votre {rx_label} du {formatted_date}.")
        }
        (PdfLocale::En, true) => format!("Please find attached your {rx_label}."),
        (PdfLocale::En, false) => {
            format!("Please find attached your {rx_label} dated {formatted_date}.")
        }
    }
}

pub async fn prepare_prescription_mail_inner(
    pool: &SqlitePool,
    user_id: i64,
    office: Office,
    id: i64,
    locale: PdfLocale,
    signature: Option<PdfSignatureImage>,
) -> Result<PreparedPrescriptionMail, AppError> {
    let ctx = load_prescription_message_context(pool, user_id, office, id, locale).await?;

    let (recipient_email, body) = build_patient_mail_envelope(
        &ctx.patient,
        &ctx.office,
        locale,
        "Cannot send prescription because the patient does not have a valid email address.",
        |_| build_prescription_intro(locale, ctx.rx_label, &ctx.formatted_date),
    )?;

    let pdf_bytes = build_prescription_pdf(
        &PrescriptionPdfData {
            office: ctx.office,
            patient: ctx.patient,
            prescription: ctx.prescription,
            signature,
        },
        locale,
    );

    Ok(PreparedPrescriptionMail {
        recipient_email,
        subject: ctx.subject,
        body,
        pdf_bytes,
    })
}

pub async fn prepare_prescription_message_preview_inner(
    pool: &SqlitePool,
    user_id: i64,
    office: Office,
    id: i64,
    locale: PdfLocale,
) -> Result<PreparedMessagePreview, AppError> {
    let ctx = load_prescription_message_context(pool, user_id, office, id, locale).await?;
    let recipient_phone = require_patient_mobile_phone(
        &ctx.patient,
        "Cannot send prescription via Apple Messages because the patient does not have a valid mobile phone number.",
    )?;
    let message_body = build_patient_message_body(&ctx.patient, &ctx.office, locale, |_| {
        build_prescription_intro(locale, ctx.rx_label, &ctx.formatted_date)
    });

    Ok(PreparedMessagePreview {
        recipient_phone: recipient_phone.into_string(),
        patient_name: patient_full_name(&ctx.patient),
        message_body,
        attachment_name: ctx.attachment_name,
    })
}

pub async fn prepare_prescription_message_inner(
    pool: &SqlitePool,
    user_id: i64,
    office: Office,
    id: i64,
    locale: PdfLocale,
    signature: Option<PdfSignatureImage>,
    custom_body: Option<&str>,
) -> Result<PreparedPrescriptionMessage, AppError> {
    let ctx = load_prescription_message_context(pool, user_id, office, id, locale).await?;
    let recipient_phone = require_patient_mobile_phone(
        &ctx.patient,
        "Cannot send prescription via Apple Messages because the patient does not have a valid mobile phone number.",
    )?;
    let body = resolve_message_body(custom_body, &ctx.patient, &ctx.office, locale, |_| {
        build_prescription_intro(locale, ctx.rx_label, &ctx.formatted_date)
    })?;

    let pdf_bytes = build_prescription_pdf(
        &PrescriptionPdfData {
            office: ctx.office,
            patient: ctx.patient,
            prescription: ctx.prescription,
            signature,
        },
        locale,
    );

    Ok(PreparedPrescriptionMessage {
        recipient_phone,
        attachment_name: ctx.attachment_name,
        body,
        pdf_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::patients::{create_patient_inner, update_patient_inner, PatientInput};
    use crate::test_support::{sample_patient_input, setup_test_db};

    fn sample_rx_patient(email: Option<&str>, pod_grade: Option<i64>) -> PatientInput {
        let mut input = sample_patient_input(Some("Alice"), "Martin");
        input.email = email.map(str::to_string);
        input.address = Some("4 Rue Victor Hugo".to_string());
        input.postal_code = Some("69002".to_string());
        input.diabetic = pod_grade.is_some();
        input.pod_grade = pod_grade;
        input
    }

    #[tokio::test]
    #[expect(
        clippy::too_many_lines,
        reason = "End-to-end test covering prescription CRUD, POD grade guard, PDF, and mail"
    )]
    async fn prescription_crud_grade_guard_pdf_and_mail() {
        let (pool, user, mut office) = setup_test_db().await;
        office.name = Some("Cabinet Podologie".to_string());
        office.city = Some("Lyon".to_string());

        let pat_no_grade = create_patient_inner(
            &pool,
            user.id,
            sample_rx_patient(Some("alice@example.fr"), None),
        )
        .await
        .unwrap();

        // Insoles prescription succeeds for non-diabetic patient without grade
        let insoles = create_prescription_inner(
            &pool,
            user.id,
            CreatePrescriptionInput {
                patient_id: pat_no_grade.id,
                prescription_type: PRESCRIPTION_TYPE_INSOLES.to_string(),
                date: "2026-04-12".to_string(),
                care_location: None,
                annual_sessions: None,
                note: Some("Sport".to_string()),
            },
        )
        .await
        .unwrap();
        assert_eq!(insoles.prescription_type, PRESCRIPTION_TYPE_INSOLES);
        assert!(insoles.pod_grade.is_none());

        // POD gradation blocked when patient has no pod_grade
        let blocked_err = create_prescription_inner(
            &pool,
            user.id,
            CreatePrescriptionInput {
                patient_id: pat_no_grade.id,
                prescription_type: PRESCRIPTION_TYPE_POD_GRADATION.to_string(),
                date: "2026-04-12".to_string(),
                care_location: None,
                annual_sessions: None,
                note: None,
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(
            blocked_err,
            AppError::Blocked { ref code, .. } if code == "patient_pod_grade_required"
        ));

        // Update patient to grade 2, then POD prescription succeeds with defaults
        update_patient_inner(
            &pool,
            user.id,
            pat_no_grade.id,
            sample_rx_patient(Some("alice@example.fr"), Some(2)),
        )
        .await
        .unwrap();

        let pod = create_prescription_inner(
            &pool,
            user.id,
            CreatePrescriptionInput {
                patient_id: pat_no_grade.id,
                prescription_type: PRESCRIPTION_TYPE_POD_GRADATION.to_string(),
                date: "2026-04-13".to_string(),
                care_location: None,
                annual_sessions: None,
                note: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(pod.pod_grade, Some(2));
        assert_eq!(pod.care_location.as_deref(), Some("DOMICILE"));
        assert_eq!(pod.annual_sessions, Some(5));

        let listed = list_prescriptions_inner(&pool, user.id, pat_no_grade.id)
            .await
            .unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].id, pod.id);

        // Prepare PDF and Mail
        let pdf_bytes = prepare_prescription_pdf_inner(
            &pool,
            user.id,
            office.clone(),
            pod.id,
            PdfLocale::Fr,
            None,
        )
        .await
        .unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_bytes.ends_with(b"%%EOF\n"));

        let mail = prepare_prescription_mail_inner(
            &pool,
            user.id,
            office.clone(),
            pod.id,
            PdfLocale::Fr,
            None,
        )
        .await
        .unwrap();
        assert_eq!(mail.recipient_email, "alice@example.fr");
        assert!(mail.subject.contains("Ordonnance"));
        assert!(mail.body.contains("Bonjour Alice Martin,"));

        // Non-owned user cannot access or delete
        let other_err = delete_prescription_inner(&pool, user.id + 100, pod.id)
            .await
            .unwrap_err();
        assert!(matches!(other_err, AppError::NotFound { .. }));

        // Patient without valid email is blocked for mail
        let pat_no_mail = create_patient_inner(&pool, user.id, sample_rx_patient(None, Some(3)))
            .await
            .unwrap();
        let rx_no_mail = create_prescription_inner(
            &pool,
            user.id,
            CreatePrescriptionInput {
                patient_id: pat_no_mail.id,
                prescription_type: PRESCRIPTION_TYPE_POD_GRADATION.to_string(),
                date: "2026-04-14".to_string(),
                care_location: Some("CABINET".to_string()),
                annual_sessions: Some(8),
                note: None,
            },
        )
        .await
        .unwrap();
        let mail_err = prepare_prescription_mail_inner(
            &pool,
            user.id,
            office,
            rx_no_mail.id,
            PdfLocale::En,
            None,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            mail_err,
            AppError::Blocked { ref code, .. } if code == "patient_email_required"
        ));

        delete_prescription_inner(&pool, user.id, insoles.id)
            .await
            .unwrap();
        assert_eq!(
            list_prescriptions_inner(&pool, user.id, pat_no_grade.id)
                .await
                .unwrap()
                .len(),
            1
        );
    }

    #[tokio::test]
    #[expect(
        clippy::too_many_lines,
        reason = "End-to-end test covering mobile phone guard, preview, custom body, and validation"
    )]
    async fn prescription_message_requires_sanitized_mobile_phone_and_allows_missing_email() {
        let (pool, user, mut office) = setup_test_db().await;
        office.name = Some("Cabinet Podologie".to_string());

        let mut landline_only = sample_rx_patient(None, Some(1));
        landline_only.phone = Some("04 72 00 11 22".to_string());
        landline_only.mobile_phone = None;
        let pat_landline = create_patient_inner(&pool, user.id, landline_only)
            .await
            .unwrap();
        let rx_landline = create_prescription_inner(
            &pool,
            user.id,
            CreatePrescriptionInput {
                patient_id: pat_landline.id,
                prescription_type: PRESCRIPTION_TYPE_INSOLES.to_string(),
                date: "2026-04-15".to_string(),
                care_location: None,
                annual_sessions: None,
                note: None,
            },
        )
        .await
        .unwrap();

        let err = prepare_prescription_message_preview_inner(
            &pool,
            user.id,
            office.clone(),
            rx_landline.id,
            PdfLocale::Fr,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            err,
            AppError::Blocked { ref code, .. } if code == "patient_mobile_phone_required"
        ));

        let mut mobile_only = sample_rx_patient(None, None);
        mobile_only.mobile_phone = Some("06 12 34 56 78".to_string());
        let pat_mobile = create_patient_inner(&pool, user.id, mobile_only)
            .await
            .unwrap();
        let rx_mobile = create_prescription_inner(
            &pool,
            user.id,
            CreatePrescriptionInput {
                patient_id: pat_mobile.id,
                prescription_type: PRESCRIPTION_TYPE_INSOLES.to_string(),
                date: "2026-04-16".to_string(),
                care_location: None,
                annual_sessions: None,
                note: None,
            },
        )
        .await
        .unwrap();

        let preview = prepare_prescription_message_preview_inner(
            &pool,
            user.id,
            office.clone(),
            rx_mobile.id,
            PdfLocale::Fr,
        )
        .await
        .unwrap();
        assert_eq!(preview.recipient_phone, "+33612345678");
        assert_eq!(preview.patient_name, "Alice Martin");
        assert_eq!(
            preview.attachment_name,
            format!("ordonnance-{}.pdf", rx_mobile.id)
        );
        assert!(preview.message_body.contains("Bonjour Alice Martin,"));

        let prepared = prepare_prescription_message_inner(
            &pool,
            user.id,
            office.clone(),
            rx_mobile.id,
            PdfLocale::En,
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(prepared.recipient_phone.as_str(), "+33612345678");
        assert_eq!(
            prepared.attachment_name,
            format!("prescription-{}.pdf", rx_mobile.id)
        );
        assert!(prepared.body.contains("Hello Alice Martin,"));
        assert!(prepared.pdf_bytes.starts_with(b"%PDF-1.4\n"));

        let customized = prepare_prescription_message_inner(
            &pool,
            user.id,
            office.clone(),
            rx_mobile.id,
            PdfLocale::Fr,
            None,
            Some("  Texte personnalisé  "),
        )
        .await
        .unwrap();
        assert_eq!(customized.body, "Texte personnalisé");

        let empty_err = prepare_prescription_message_inner(
            &pool,
            user.id,
            office.clone(),
            rx_mobile.id,
            PdfLocale::Fr,
            None,
            Some("   "),
        )
        .await
        .unwrap_err();
        assert!(empty_err
            .validation_errors()
            .unwrap()
            .iter()
            .any(|f| f.field == "message_body" && f.code == "required"));

        let other_err = prepare_prescription_message_preview_inner(
            &pool,
            user.id + 42,
            office,
            rx_mobile.id,
            PdfLocale::Fr,
        )
        .await
        .unwrap_err();
        assert!(matches!(other_err, AppError::NotFound { .. }));
    }
}
