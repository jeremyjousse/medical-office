pub mod invoice;
pub mod prescription;

pub use invoice::build_treatment_invoice_pdf;
pub use prescription::build_prescription_pdf;

use super::builder::{
    format_slip_date, wrap_text, PdfBuilder, PdfLocale, PdfSignatureImage, CONTENT_WIDTH, MARGIN_X,
    PAGE_WIDTH,
};
use crate::models::{MedicalTreatmentView, Office, PatientView, Payment, Prescription};

#[derive(Debug, Clone)]
pub struct TreatmentInvoiceData {
    pub office: Office,
    pub patient: PatientView,
    pub treatment: MedicalTreatmentView,
    pub payments: Vec<Payment>,
    pub signature: Option<PdfSignatureImage>,
}

#[derive(Debug, Clone)]
pub struct PrescriptionPdfData {
    pub office: Office,
    pub patient: PatientView,
    pub prescription: Prescription,
    pub signature: Option<PdfSignatureImage>,
}

#[derive(Clone, Copy)]
pub(super) struct WrappedTextStyle {
    pub font_size: f64,
    pub bold: bool,
    pub rgb: (f64, f64, f64),
    pub line_height: f64,
}

const HEADING_STYLE: WrappedTextStyle = WrappedTextStyle {
    font_size: 10.5,
    bold: true,
    rgb: (0.10, 0.12, 0.16),
    line_height: 13.5,
};

const SUBHEADING_STYLE: WrappedTextStyle = WrappedTextStyle {
    font_size: 9.8,
    bold: true,
    rgb: (0.15, 0.18, 0.22),
    line_height: 13.0,
};

const BODY_STYLE: WrappedTextStyle = WrappedTextStyle {
    font_size: 9.5,
    bold: false,
    rgb: (0.20, 0.23, 0.28),
    line_height: 12.5,
};

const MUTED_STYLE: WrappedTextStyle = WrappedTextStyle {
    font_size: 9.5,
    bold: false,
    rgb: (0.35, 0.39, 0.45),
    line_height: 12.5,
};

pub(super) fn draw_wrapped_block(
    pdf: &mut PdfBuilder,
    x: f64,
    start_y: f64,
    max_width: f64,
    text: &str,
    style: WrappedTextStyle,
) -> f64 {
    let mut y = start_y;
    for paragraph in text.split('\n') {
        let trimmed = paragraph.trim();
        if trimmed.is_empty() {
            y += style.line_height * 0.6;
            continue;
        }
        for line in wrap_text(trimmed, max_width, style.font_size, style.bold) {
            pdf.draw_text(x, y, &line, style.font_size, style.bold, style.rgb);
            y += style.line_height;
        }
    }
    y
}

pub(super) fn format_place_and_date(
    office: &Office,
    raw_date: Option<&str>,
    locale: PdfLocale,
) -> String {
    let date_formatted = format_slip_date(raw_date, locale);
    let city = office.city.as_deref().unwrap_or("").trim();
    match (locale, city.is_empty(), date_formatted.is_empty()) {
        (_, _, true) => city.to_string(),
        (_, true, false) => date_formatted,
        (PdfLocale::Fr, false, false) => format!("{city}, le {date_formatted}"),
        (PdfLocale::En, false, false) => format!("{city}, {date_formatted}"),
    }
}

pub(super) fn draw_document_top_header(
    pdf: &mut PdfBuilder,
    title: &str,
    ref_id: i64,
    right_subtitle: &str,
    locale: PdfLocale,
) {
    pdf.draw_text(
        MARGIN_X,
        pdf.y() + 14.0,
        title,
        18.0,
        true,
        (0.10, 0.12, 0.16),
    );

    let ref_label = match locale {
        PdfLocale::Fr => format!("N° {ref_id}"),
        PdfLocale::En => format!("No. {ref_id}"),
    };
    pdf.draw_text_right(
        MARGIN_X + CONTENT_WIDTH,
        pdf.y() + 11.0,
        &ref_label,
        10.5,
        true,
        (0.15, 0.18, 0.22),
    );
    if !right_subtitle.is_empty() {
        pdf.draw_text_right(
            MARGIN_X + CONTENT_WIDTH,
            pdf.y() + 24.0,
            right_subtitle,
            9.5,
            false,
            (0.40, 0.44, 0.50),
        );
    }

    pdf.advance_y(30.0);
    pdf.draw_line(
        MARGIN_X,
        pdf.y(),
        PAGE_WIDTH - MARGIN_X,
        pdf.y(),
        0.75,
        (0.82, 0.85, 0.89),
    );
    pdf.advance_y(18.0);
}

fn non_empty_trimmed(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|s| !s.is_empty())
}

fn join_non_empty(parts: &[Option<&str>]) -> String {
    parts
        .iter()
        .filter_map(|p| non_empty_trimmed(*p))
        .collect::<Vec<_>>()
        .join(" ")
}

fn draw_office_header_column(
    pdf: &mut PdfBuilder,
    off: &Office,
    start_y: f64,
    left_w: f64,
    locale: PdfLocale,
) -> f64 {
    let mut left_y = start_y;
    let practitioner_name = join_non_empty(&[
        off.practitioner_first_name.as_deref(),
        off.practitioner_last_name.as_deref(),
    ]);
    if !practitioner_name.is_empty() {
        left_y = draw_wrapped_block(
            pdf,
            MARGIN_X,
            left_y,
            left_w,
            &practitioner_name,
            HEADING_STYLE,
        );
    }
    if let Some(title) = non_empty_trimmed(off.practitioner_title.as_deref()) {
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, title, BODY_STYLE);
    }
    if let Some(name) = non_empty_trimmed(off.name.as_deref()) {
        let style = if practitioner_name.is_empty() {
            HEADING_STYLE
        } else {
            SUBHEADING_STYLE
        };
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, name, style);
    }
    if let Some(addr) = non_empty_trimmed(off.address.as_deref()) {
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, addr, BODY_STYLE);
    }
    let office_city_line = join_non_empty(&[off.postal_code.as_deref(), off.city.as_deref()]);
    if !office_city_line.is_empty() {
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, &office_city_line, BODY_STYLE);
    }
    if let Some(phone) = non_empty_trimmed(off.phone.as_deref()) {
        let phone_line = match locale {
            PdfLocale::Fr => format!("Tél. : {phone}"),
            PdfLocale::En => format!("Phone: {phone}"),
        };
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, &phone_line, BODY_STYLE);
    }
    if let Some(email) = non_empty_trimmed(off.email.as_deref()) {
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, email, BODY_STYLE);
    }
    if let Some(website) = non_empty_trimmed(off.website.as_deref()) {
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, website, BODY_STYLE);
    }
    if let Some(adeli) = non_empty_trimmed(off.adeli_number.as_deref()) {
        let adeli_line = match locale {
            PdfLocale::Fr => format!("N° ADELI : {adeli}"),
            PdfLocale::En => format!("ADELI No.: {adeli}"),
        };
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, &adeli_line, MUTED_STYLE);
    }
    if let Some(rpps) = non_empty_trimmed(off.rpps_number.as_deref()) {
        let rpps_line = match locale {
            PdfLocale::Fr => format!("N° RPPS : {rpps}"),
            PdfLocale::En => format!("RPPS No.: {rpps}"),
        };
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, &rpps_line, MUTED_STYLE);
    }
    left_y
}

fn draw_patient_header_column(
    pdf: &mut PdfBuilder,
    pat: &PatientView,
    start_y: f64,
    right_x: f64,
    right_w: f64,
    patient_section_label: &str,
) -> f64 {
    let mut right_y = start_y;
    pdf.draw_text(
        right_x,
        right_y,
        patient_section_label,
        8.5,
        true,
        (0.45, 0.48, 0.54),
    );
    right_y += 13.0;

    let patient_name = join_non_empty(&[pat.first_name.as_deref(), pat.last_name.as_deref()]);
    if !patient_name.is_empty() {
        right_y = draw_wrapped_block(pdf, right_x, right_y, right_w, &patient_name, HEADING_STYLE);
    }
    if let Some(addr) = non_empty_trimmed(pat.address.as_deref()) {
        right_y = draw_wrapped_block(pdf, right_x, right_y, right_w, addr, BODY_STYLE);
    }
    let patient_city_line = join_non_empty(&[pat.postal_code.as_deref(), pat.city.as_deref()]);
    if !patient_city_line.is_empty() {
        right_y = draw_wrapped_block(
            pdf,
            right_x,
            right_y,
            right_w,
            &patient_city_line,
            BODY_STYLE,
        );
    }
    if let Some(country) = non_empty_trimmed(pat.country_name.as_deref()) {
        right_y = draw_wrapped_block(pdf, right_x, right_y, right_w, country, BODY_STYLE);
    }
    if let Some(email) = non_empty_trimmed(pat.email.as_deref()) {
        right_y = draw_wrapped_block(pdf, right_x, right_y, right_w, email, MUTED_STYLE);
    }
    right_y
}

pub(super) fn draw_office_and_patient_header(
    pdf: &mut PdfBuilder,
    off: &Office,
    pat: &PatientView,
    patient_section_label: &str,
    locale: PdfLocale,
) {
    let col_gap = 25.0;
    let left_w = 245.0;
    let right_x = MARGIN_X + left_w + col_gap;
    let right_w = CONTENT_WIDTH - left_w - col_gap;
    let start_y = pdf.y() + 10.0;

    let left_y = draw_office_header_column(pdf, off, start_y, left_w, locale);
    let right_y =
        draw_patient_header_column(pdf, pat, start_y, right_x, right_w, patient_section_label);

    pdf.advance_to_at_least(left_y.max(right_y) + 18.0);
}

pub(super) fn draw_signature_block(
    pdf: &mut PdfBuilder,
    office: &Office,
    signature: Option<&PdfSignatureImage>,
    locale: PdfLocale,
) {
    let max_w = 160.0;
    let max_h = 64.0;
    let sig_x = MARGIN_X + CONTENT_WIDTH - max_w;
    let needed_h = if signature.is_some() { 92.0 } else { 32.0 };
    pdf.ensure_space(needed_h, &mut |_| {});

    let label = match locale {
        PdfLocale::Fr => "Signature du praticien",
        PdfLocale::En => "Practitioner signature",
    };
    pdf.draw_text(sig_x, pdf.y() + 10.0, label, 9.0, true, (0.25, 0.28, 0.34));
    pdf.advance_y(18.0);

    let practitioner_name = join_non_empty(&[
        office.practitioner_first_name.as_deref(),
        office.practitioner_last_name.as_deref(),
    ]);
    if !practitioner_name.is_empty() {
        pdf.draw_text(
            sig_x,
            pdf.y() + 6.0,
            &practitioner_name,
            8.8,
            false,
            (0.35, 0.39, 0.45),
        );
        pdf.advance_y(14.0);
    }

    if let Some(sig) = signature {
        let img_idx = pdf.add_image(sig.clone());
        let drawn_h = pdf.draw_image(img_idx, sig_x, pdf.y(), max_w, max_h);
        pdf.advance_y(drawn_h + 10.0);
    } else {
        pdf.advance_y(18.0);
    }
}
