use super::get_treatment_detail_inner;
use crate::commands::patients::get_patient_inner;
use crate::error::AppError;
use crate::models::{MedicalTreatmentView, Office, PatientView, Payment};
use crate::pdf::{
    build_treatment_invoice_pdf, format_slip_date, PdfLocale, PdfSignatureImage,
    TreatmentInvoiceData,
};
use crate::platform::{
    build_patient_mail_envelope, build_patient_message_body, patient_full_name,
    require_patient_mobile_phone, resolve_message_body, PreparedMessagePreview,
    SanitizedMobilePhone,
};
use sqlx::SqlitePool;

#[derive(Debug, Clone)]
pub struct PreparedTreatmentInvoice {
    pub recipient_email: String,
    pub subject: String,
    pub body: String,
    pub pdf_bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct PreparedTreatmentInvoiceMessage {
    pub recipient_phone: SanitizedMobilePhone,
    pub attachment_name: String,
    pub body: String,
    pub pdf_bytes: Vec<u8>,
}

struct TreatmentInvoiceContext {
    office: Office,
    patient: PatientView,
    treatment: MedicalTreatmentView,
    payments: Vec<Payment>,
    subject: String,
    attachment_name: String,
    formatted_date: String,
    treatment_name: String,
}

async fn load_treatment_invoice_context(
    pool: &SqlitePool,
    user_id: i64,
    office: Office,
    id: i64,
    locale: PdfLocale,
) -> Result<TreatmentInvoiceContext, AppError> {
    let detail = get_treatment_detail_inner(pool, user_id, id).await?;
    let patient_id = detail
        .treatment
        .patient_id
        .ok_or_else(|| AppError::not_found("Patient for medical treatment not found."))?;
    let patient = get_patient_inner(pool, user_id, patient_id).await?;

    let treatment_name = detail
        .treatment
        .treatment_type_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(match locale {
            PdfLocale::Fr => "Soin médical",
            PdfLocale::En => "Medical treatment",
        })
        .to_string();

    let formatted_date = format_slip_date(detail.treatment.date.as_deref(), locale);
    let subject = match (locale, formatted_date.is_empty()) {
        (PdfLocale::Fr, true) => format!("Facture n° {id} — {treatment_name}"),
        (PdfLocale::Fr, false) => format!("Facture n° {id} — {treatment_name} ({formatted_date})"),
        (PdfLocale::En, true) => format!("Invoice #{id} — {treatment_name}"),
        (PdfLocale::En, false) => format!("Invoice #{id} — {treatment_name} ({formatted_date})"),
    };
    let attachment_name = match locale {
        PdfLocale::Fr => format!("facture-{id}.pdf"),
        PdfLocale::En => format!("invoice-{id}.pdf"),
    };

    Ok(TreatmentInvoiceContext {
        office,
        patient,
        treatment: detail.treatment,
        payments: detail.payments,
        subject,
        attachment_name,
        formatted_date,
        treatment_name,
    })
}

fn build_invoice_intro(locale: PdfLocale, treatment_name: &str, formatted_date: &str) -> String {
    match (locale, formatted_date.is_empty()) {
        (PdfLocale::Fr, true) => format!(
            "Veuillez trouver ci-joint la facture correspondant à votre soin médical ({treatment_name})."
        ),
        (PdfLocale::Fr, false) => format!(
            "Veuillez trouver ci-joint la facture correspondant à votre soin médical ({treatment_name}) du {formatted_date}."
        ),
        (PdfLocale::En, true) => format!(
            "Please find attached the invoice for your medical treatment ({treatment_name})."
        ),
        (PdfLocale::En, false) => format!(
            "Please find attached the invoice for your medical treatment ({treatment_name}) on {formatted_date}."
        ),
    }
}

pub async fn prepare_treatment_invoice_inner(
    pool: &SqlitePool,
    user_id: i64,
    office: Office,
    id: i64,
    locale: PdfLocale,
    signature: Option<PdfSignatureImage>,
) -> Result<PreparedTreatmentInvoice, AppError> {
    let ctx = load_treatment_invoice_context(pool, user_id, office, id, locale).await?;

    let (recipient_email, body) = build_patient_mail_envelope(
        &ctx.patient,
        &ctx.office,
        locale,
        "Cannot send invoice because the patient does not have a valid email address.",
        |_| build_invoice_intro(locale, &ctx.treatment_name, &ctx.formatted_date),
    )?;

    let invoice_data = TreatmentInvoiceData {
        office: ctx.office,
        patient: ctx.patient,
        treatment: ctx.treatment,
        payments: ctx.payments,
        signature,
    };
    let pdf_bytes = build_treatment_invoice_pdf(&invoice_data, locale);

    Ok(PreparedTreatmentInvoice {
        recipient_email,
        subject: ctx.subject,
        body,
        pdf_bytes,
    })
}

pub async fn prepare_treatment_invoice_message_preview_inner(
    pool: &SqlitePool,
    user_id: i64,
    office: Office,
    id: i64,
    locale: PdfLocale,
) -> Result<PreparedMessagePreview, AppError> {
    let ctx = load_treatment_invoice_context(pool, user_id, office, id, locale).await?;
    let recipient_phone = require_patient_mobile_phone(
        &ctx.patient,
        "Cannot send invoice via Apple Messages because the patient does not have a valid mobile phone number.",
    )?;
    let message_body = build_patient_message_body(&ctx.patient, &ctx.office, locale, |_| {
        build_invoice_intro(locale, &ctx.treatment_name, &ctx.formatted_date)
    });

    Ok(PreparedMessagePreview {
        recipient_phone: recipient_phone.into_string(),
        patient_name: patient_full_name(&ctx.patient),
        message_body,
        attachment_name: ctx.attachment_name,
    })
}

pub async fn prepare_treatment_invoice_message_inner(
    pool: &SqlitePool,
    user_id: i64,
    office: Office,
    id: i64,
    locale: PdfLocale,
    signature: Option<PdfSignatureImage>,
    custom_body: Option<&str>,
) -> Result<PreparedTreatmentInvoiceMessage, AppError> {
    let ctx = load_treatment_invoice_context(pool, user_id, office, id, locale).await?;
    let recipient_phone = require_patient_mobile_phone(
        &ctx.patient,
        "Cannot send invoice via Apple Messages because the patient does not have a valid mobile phone number.",
    )?;
    let body = resolve_message_body(custom_body, &ctx.patient, &ctx.office, locale, |_| {
        build_invoice_intro(locale, &ctx.treatment_name, &ctx.formatted_date)
    })?;

    let invoice_data = TreatmentInvoiceData {
        office: ctx.office,
        patient: ctx.patient,
        treatment: ctx.treatment,
        payments: ctx.payments,
        signature,
    };
    let pdf_bytes = build_treatment_invoice_pdf(&invoice_data, locale);

    Ok(PreparedTreatmentInvoiceMessage {
        recipient_phone,
        attachment_name: ctx.attachment_name,
        body,
        pdf_bytes,
    })
}
