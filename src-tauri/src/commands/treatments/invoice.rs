use super::get_treatment_detail_inner;
use crate::commands::patients::get_patient_inner;
use crate::error::AppError;
use crate::models::Office;
use crate::pdf::{
    build_treatment_invoice_pdf, format_slip_date, PdfLocale, PdfSignatureImage,
    TreatmentInvoiceData,
};
use crate::platform::build_patient_mail_envelope;
use sqlx::SqlitePool;

#[derive(Debug, Clone)]
pub struct PreparedTreatmentInvoice {
    pub recipient_email: String,
    pub subject: String,
    pub body: String,
    pub pdf_bytes: Vec<u8>,
}

pub async fn prepare_treatment_invoice_inner(
    pool: &SqlitePool,
    user_id: i64,
    office: Office,
    id: i64,
    locale: PdfLocale,
    signature: Option<PdfSignatureImage>,
) -> Result<PreparedTreatmentInvoice, AppError> {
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
        });

    let formatted_date = format_slip_date(detail.treatment.date.as_deref(), locale);
    let subject = match (locale, formatted_date.is_empty()) {
        (PdfLocale::Fr, true) => format!("Facture n° {id} — {treatment_name}"),
        (PdfLocale::Fr, false) => format!("Facture n° {id} — {treatment_name} ({formatted_date})"),
        (PdfLocale::En, true) => format!("Invoice #{id} — {treatment_name}"),
        (PdfLocale::En, false) => format!("Invoice #{id} — {treatment_name} ({formatted_date})"),
    };

    let (recipient_email, body) = build_patient_mail_envelope(
        &patient,
        &office,
        locale,
        "Cannot send invoice because the patient does not have a valid email address.",
        |_| {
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
        },
    )?;

    let invoice_data = TreatmentInvoiceData {
        office,
        patient,
        treatment: detail.treatment,
        payments: detail.payments,
        signature,
    };
    let pdf_bytes = build_treatment_invoice_pdf(&invoice_data, locale);

    Ok(PreparedTreatmentInvoice {
        recipient_email,
        subject,
        body,
        pdf_bytes,
    })
}
