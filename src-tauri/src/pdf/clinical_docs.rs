use super::builder::{
    format_eur, format_slip_date, wrap_text, PdfBuilder, PdfLocale, PdfSignatureImage,
    CONTENT_WIDTH, MARGIN_X, PAGE_WIDTH,
};
use super::reports::payment_type_label;
use crate::commands::patients::PatientView;
use crate::commands::treatments::MedicalTreatmentView;
use crate::models::{from_cents, to_cents, Office, Payment, Prescription};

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

fn treatment_location_label(location_id: Option<i64>, locale: PdfLocale) -> &'static str {
    match (locale, location_id) {
        (PdfLocale::Fr, Some(1)) => "Cabinet",
        (PdfLocale::Fr, Some(2)) => "Domicile",
        (PdfLocale::En, Some(1)) => "Office",
        (PdfLocale::En, Some(2)) => "Home",
        _ => "—",
    }
}

#[derive(Clone, Copy)]
struct WrappedTextStyle {
    font_size: f64,
    bold: bool,
    rgb: (f64, f64, f64),
    line_height: f64,
}

fn draw_wrapped_block(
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

fn format_place_and_date(office: &Office, raw_date: Option<&str>, locale: PdfLocale) -> String {
    let date_formatted = format_slip_date(raw_date, locale);
    let city = office.city.as_deref().unwrap_or("").trim();
    match (locale, city.is_empty(), date_formatted.is_empty()) {
        (_, _, true) => city.to_string(),
        (_, true, false) => date_formatted,
        (PdfLocale::Fr, false, false) => format!("{city}, le {date_formatted}"),
        (PdfLocale::En, false, false) => format!("{city}, {date_formatted}"),
    }
}

fn draw_document_top_header(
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

fn draw_office_and_patient_header(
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

    let heading_style = WrappedTextStyle {
        font_size: 10.5,
        bold: true,
        rgb: (0.10, 0.12, 0.16),
        line_height: 13.5,
    };
    let subheading_style = WrappedTextStyle {
        font_size: 9.8,
        bold: true,
        rgb: (0.15, 0.18, 0.22),
        line_height: 13.0,
    };
    let body_style = WrappedTextStyle {
        font_size: 9.5,
        bold: false,
        rgb: (0.20, 0.23, 0.28),
        line_height: 12.5,
    };
    let muted_style = WrappedTextStyle {
        font_size: 9.5,
        bold: false,
        rgb: (0.35, 0.39, 0.45),
        line_height: 12.5,
    };

    let mut left_y = pdf.y() + 10.0;
    let practitioner_name = [
        off.practitioner_first_name.as_deref().unwrap_or("").trim(),
        off.practitioner_last_name.as_deref().unwrap_or("").trim(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    if !practitioner_name.is_empty() {
        left_y = draw_wrapped_block(
            pdf,
            MARGIN_X,
            left_y,
            left_w,
            &practitioner_name,
            heading_style,
        );
    }
    if let Some(title) = off
        .practitioner_title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, title, body_style);
    }
    if let Some(name) = off.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let style = if practitioner_name.is_empty() {
            heading_style
        } else {
            subheading_style
        };
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, name, style);
    }
    if let Some(addr) = off
        .address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, addr, body_style);
    }
    let office_city_line = [
        off.postal_code.as_deref().unwrap_or("").trim(),
        off.city.as_deref().unwrap_or("").trim(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    if !office_city_line.is_empty() {
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, &office_city_line, body_style);
    }
    if let Some(phone) = off
        .phone
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let phone_line = match locale {
            PdfLocale::Fr => format!("Tél. : {phone}"),
            PdfLocale::En => format!("Phone: {phone}"),
        };
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, &phone_line, body_style);
    }
    if let Some(email) = off
        .email
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, email, body_style);
    }
    if let Some(website) = off
        .website
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, website, body_style);
    }
    if let Some(adeli) = off
        .adeli_number
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let adeli_line = match locale {
            PdfLocale::Fr => format!("N° ADELI : {adeli}"),
            PdfLocale::En => format!("ADELI No.: {adeli}"),
        };
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, &adeli_line, muted_style);
    }
    if let Some(rpps) = off
        .rpps_number
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let rpps_line = match locale {
            PdfLocale::Fr => format!("N° RPPS : {rpps}"),
            PdfLocale::En => format!("RPPS No.: {rpps}"),
        };
        left_y = draw_wrapped_block(pdf, MARGIN_X, left_y, left_w, &rpps_line, muted_style);
    }

    let mut right_y = pdf.y() + 10.0;
    pdf.draw_text(
        right_x,
        right_y,
        patient_section_label,
        8.5,
        true,
        (0.45, 0.48, 0.54),
    );
    right_y += 13.0;

    let patient_name = [
        pat.first_name.as_deref().unwrap_or("").trim(),
        pat.last_name.as_deref().unwrap_or("").trim(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    if !patient_name.is_empty() {
        right_y = draw_wrapped_block(pdf, right_x, right_y, right_w, &patient_name, heading_style);
    }
    if let Some(addr) = pat
        .address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        right_y = draw_wrapped_block(pdf, right_x, right_y, right_w, addr, body_style);
    }
    let patient_city_line = [
        pat.postal_code.as_deref().unwrap_or("").trim(),
        pat.city.as_deref().unwrap_or("").trim(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    if !patient_city_line.is_empty() {
        right_y = draw_wrapped_block(
            pdf,
            right_x,
            right_y,
            right_w,
            &patient_city_line,
            body_style,
        );
    }
    if let Some(country) = pat
        .country_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        right_y = draw_wrapped_block(pdf, right_x, right_y, right_w, country, body_style);
    }
    if let Some(email) = pat
        .email
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        right_y = draw_wrapped_block(pdf, right_x, right_y, right_w, email, muted_style);
    }

    pdf.advance_to_at_least(left_y.max(right_y) + 18.0);
}

fn draw_signature_block(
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

    let practitioner_name = [
        office
            .practitioner_first_name
            .as_deref()
            .unwrap_or("")
            .trim(),
        office
            .practitioner_last_name
            .as_deref()
            .unwrap_or("")
            .trim(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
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

pub fn build_treatment_invoice_pdf(data: &TreatmentInvoiceData, locale: PdfLocale) -> Vec<u8> {
    let mut pdf = PdfBuilder::new();
    let off = &data.office;
    let pat = &data.patient;
    let tr = &data.treatment;

    let title = match locale {
        PdfLocale::Fr => "Facture",
        PdfLocale::En => "Invoice",
    };
    let date_formatted = format_slip_date(tr.date.as_deref(), locale);
    let place_and_date = format_place_and_date(off, tr.date.as_deref(), locale);
    draw_document_top_header(&mut pdf, title, tr.id, &place_and_date, locale);

    let bill_to_label = match locale {
        PdfLocale::Fr => "Patient",
        PdfLocale::En => "Bill to",
    };
    draw_office_and_patient_header(&mut pdf, off, pat, bill_to_label, locale);

    let tr_col_widths = [235.0, 90.0, 95.0, CONTENT_WIDTH - 420.0];
    let tr_col_x = [
        MARGIN_X,
        MARGIN_X + tr_col_widths[0],
        MARGIN_X + tr_col_widths[0] + tr_col_widths[1],
        MARGIN_X + CONTENT_WIDTH,
    ];
    let tr_headers = match locale {
        PdfLocale::Fr => ["Soin médical", "Date", "Lieu", "Tarif"],
        PdfLocale::En => ["Medical treatment", "Date", "Location", "Price"],
    };

    let h = 22.0;
    pdf.draw_table_header_band(h);
    let header_y = pdf.y() + 14.5;
    pdf.draw_text(
        tr_col_x[0] + 5.0,
        header_y,
        tr_headers[0],
        8.5,
        true,
        (0.18, 0.21, 0.26),
    );
    pdf.draw_text(
        tr_col_x[1] + 5.0,
        header_y,
        tr_headers[1],
        8.5,
        true,
        (0.18, 0.21, 0.26),
    );
    pdf.draw_text(
        tr_col_x[2] + 5.0,
        header_y,
        tr_headers[2],
        8.5,
        true,
        (0.18, 0.21, 0.26),
    );
    pdf.draw_text_right(
        tr_col_x[3] - 5.0,
        header_y,
        tr_headers[3],
        8.5,
        true,
        (0.18, 0.21, 0.26),
    );
    pdf.advance_y(h);

    let type_name = tr
        .treatment_type_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("—");
    let tr_date = if date_formatted.is_empty() {
        "—"
    } else {
        date_formatted.as_str()
    };
    let tr_loc = treatment_location_label(tr.location_id, locale);
    let tr_price = format_eur(tr.price.map(|p| p.0));

    let type_lines = wrap_text(type_name, tr_col_widths[0] - 10.0, 9.5, false);
    let tr_row_h = (type_lines.len().max(1) as f64) * 12.5 + 10.0;
    let base_y = pdf.y() + 13.5;

    for (i, line) in type_lines.iter().enumerate() {
        pdf.draw_text(
            tr_col_x[0] + 5.0,
            base_y + (i as f64) * 12.5,
            line,
            9.5,
            false,
            (0.15, 0.18, 0.22),
        );
    }
    pdf.draw_text(
        tr_col_x[1] + 5.0,
        base_y,
        tr_date,
        9.5,
        false,
        (0.15, 0.18, 0.22),
    );
    pdf.draw_text(
        tr_col_x[2] + 5.0,
        base_y,
        tr_loc,
        9.5,
        false,
        (0.15, 0.18, 0.22),
    );
    pdf.draw_text_right(
        tr_col_x[3] - 5.0,
        base_y,
        &tr_price,
        9.5,
        true,
        (0.15, 0.18, 0.22),
    );
    pdf.advance_y(tr_row_h);
    pdf.draw_line(
        MARGIN_X,
        pdf.y(),
        MARGIN_X + CONTENT_WIDTH,
        pdf.y(),
        0.5,
        (0.84, 0.87, 0.90),
    );
    pdf.advance_y(14.0);

    let status_text = match (locale, tr.status == Some(1)) {
        (PdfLocale::Fr, true) => "Statut : Payé",
        (PdfLocale::Fr, false) => "Statut : Impayé",
        (PdfLocale::En, true) => "Status: Paid",
        (PdfLocale::En, false) => "Status: Unpaid",
    };
    let status_rgb = if tr.status == Some(1) {
        (0.12, 0.45, 0.25)
    } else {
        (0.68, 0.36, 0.06)
    };
    pdf.draw_text(MARGIN_X, pdf.y(), status_text, 9.5, true, status_rgb);
    pdf.advance_y(22.0);

    let payments_heading = match locale {
        PdfLocale::Fr => "Paiements enregistrés",
        PdfLocale::En => "Recorded payments",
    };
    pdf.ensure_space(40.0, &mut |_| {});
    pdf.draw_text(
        MARGIN_X,
        pdf.y(),
        payments_heading,
        10.5,
        true,
        (0.10, 0.12, 0.16),
    );
    pdf.advance_y(10.0);

    if data.payments.is_empty() {
        let empty_msg = match locale {
            PdfLocale::Fr => "Aucun paiement enregistré.",
            PdfLocale::En => "No payments recorded.",
        };
        pdf.draw_text(
            MARGIN_X,
            pdf.y() + 12.0,
            empty_msg,
            9.0,
            false,
            (0.45, 0.48, 0.52),
        );
        pdf.advance_y(24.0);
    } else {
        let pay_col_widths = [140.0, 255.0, CONTENT_WIDTH - 395.0];
        let pay_col_x = [
            MARGIN_X,
            MARGIN_X + pay_col_widths[0],
            MARGIN_X + CONTENT_WIDTH,
        ];
        let pay_headers = match locale {
            PdfLocale::Fr => ["Payé le", "Mode de paiement", "Montant"],
            PdfLocale::En => ["Paid at", "Payment method", "Amount"],
        };

        let draw_pay_header = |b: &mut PdfBuilder| {
            let hdr_h = 22.0;
            b.draw_table_header_band(hdr_h);
            let ty = b.y() + 14.5;
            b.draw_text(
                pay_col_x[0] + 5.0,
                ty,
                pay_headers[0],
                8.5,
                true,
                (0.18, 0.21, 0.26),
            );
            b.draw_text(
                pay_col_x[1] + 5.0,
                ty,
                pay_headers[1],
                8.5,
                true,
                (0.18, 0.21, 0.26),
            );
            b.draw_text_right(
                pay_col_x[2] - 5.0,
                ty,
                pay_headers[2],
                8.5,
                true,
                (0.18, 0.21, 0.26),
            );
            b.advance_y(hdr_h);
        };

        draw_pay_header(&mut pdf);

        for pay in &data.payments {
            let row_h = 20.0;
            pdf.ensure_space(row_h, &mut |b| draw_pay_header(b));
            let row_y = pdf.y() + 13.5;

            let paid_at = format_slip_date(pay.paid_at.as_deref(), locale);
            let paid_str = if paid_at.is_empty() {
                "—"
            } else {
                paid_at.as_str()
            };
            let ptype = payment_type_label(pay.payment_type, locale);
            let amount = format_eur(pay.amount.map(|a| a.0));

            pdf.draw_text(
                pay_col_x[0] + 5.0,
                row_y,
                paid_str,
                9.0,
                false,
                (0.15, 0.18, 0.22),
            );
            pdf.draw_text(
                pay_col_x[1] + 5.0,
                row_y,
                ptype,
                9.0,
                false,
                (0.15, 0.18, 0.22),
            );
            pdf.draw_text_right(
                pay_col_x[2] - 5.0,
                row_y,
                &amount,
                9.0,
                false,
                (0.15, 0.18, 0.22),
            );

            pdf.advance_y(row_h);
            pdf.draw_line(
                MARGIN_X,
                pdf.y(),
                MARGIN_X + CONTENT_WIDTH,
                pdf.y(),
                0.35,
                (0.90, 0.92, 0.94),
            );
        }
        pdf.advance_y(16.0);
    }

    let price_cents = tr.price.map(|p| to_cents(p.0)).unwrap_or(0);
    let paid_cents: i64 = data
        .payments
        .iter()
        .filter_map(|p| p.amount.map(|a| to_cents(a.0)))
        .sum();
    let remaining_cents = price_cents - paid_cents;

    let box_w = 240.0;
    let box_x = MARGIN_X + CONTENT_WIDTH - box_w;
    let box_h = 68.0;
    pdf.ensure_space(box_h + 10.0, &mut |_| {});

    pdf.fill_rect(box_x, pdf.y(), box_w, box_h, (0.955, 0.963, 0.975));
    pdf.draw_line(
        box_x,
        pdf.y(),
        box_x + box_w,
        pdf.y(),
        0.5,
        (0.84, 0.87, 0.90),
    );

    let (lbl_total, lbl_paid, lbl_balance) = match locale {
        PdfLocale::Fr => ("Total soin", "Total payé", "Reste à payer"),
        PdfLocale::En => ("Treatment total", "Total paid", "Balance due"),
    };

    let y1 = pdf.y() + 17.0;
    pdf.draw_text(box_x + 10.0, y1, lbl_total, 9.5, false, (0.20, 0.23, 0.28));
    pdf.draw_text_right(
        box_x + box_w - 10.0,
        y1,
        &format_eur(Some(from_cents(price_cents))),
        9.5,
        false,
        (0.15, 0.18, 0.22),
    );

    let y2 = y1 + 17.0;
    pdf.draw_text(box_x + 10.0, y2, lbl_paid, 9.5, false, (0.20, 0.23, 0.28));
    pdf.draw_text_right(
        box_x + box_w - 10.0,
        y2,
        &format_eur(Some(from_cents(paid_cents))),
        9.5,
        false,
        (0.15, 0.18, 0.22),
    );

    let sep_y = y2 + 7.0;
    pdf.draw_line(
        box_x + 8.0,
        sep_y,
        box_x + box_w - 8.0,
        sep_y,
        0.6,
        (0.76, 0.80, 0.85),
    );

    let y3 = sep_y + 16.0;
    pdf.draw_text(
        box_x + 10.0,
        y3,
        lbl_balance,
        10.5,
        true,
        (0.08, 0.10, 0.14),
    );
    pdf.draw_text_right(
        box_x + box_w - 10.0,
        y3,
        &format_eur(Some(from_cents(remaining_cents))),
        10.5,
        true,
        (0.08, 0.10, 0.14),
    );

    pdf.advance_y(box_h + 24.0);
    if data.signature.is_some() {
        draw_signature_block(&mut pdf, off, data.signature.as_ref(), locale);
    }

    pdf.finish(title)
}

pub fn build_prescription_pdf(data: &PrescriptionPdfData, locale: PdfLocale) -> Vec<u8> {
    let mut pdf = PdfBuilder::new();
    let off = &data.office;
    let pat = &data.patient;
    let rx = &data.prescription;

    let title = match locale {
        PdfLocale::Fr => "Ordonnance",
        PdfLocale::En => "Prescription",
    };
    let place_and_date = format_place_and_date(off, Some(&rx.date), locale);
    draw_document_top_header(&mut pdf, title, rx.id, &place_and_date, locale);

    draw_office_and_patient_header(&mut pdf, off, pat, "Patient", locale);

    pdf.draw_line(
        MARGIN_X,
        pdf.y(),
        PAGE_WIDTH - MARGIN_X,
        pdf.y(),
        0.6,
        (0.84, 0.87, 0.90),
    );
    pdf.advance_y(28.0);

    let heading_style = WrappedTextStyle {
        font_size: 11.5,
        bold: true,
        rgb: (0.10, 0.12, 0.16),
        line_height: 17.0,
    };
    let body_style = WrappedTextStyle {
        font_size: 11.0,
        bold: false,
        rgb: (0.15, 0.18, 0.22),
        line_height: 16.5,
    };

    if rx.prescription_type == "pod_gradation" {
        let grade = rx.pod_grade.or(pat.pod_grade).unwrap_or(1);
        let care_location = rx
            .care_location
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("DOMICILE");
        let sessions = rx.annual_sessions.unwrap_or(5);

        let (l1, l2, l3, l4, l5) = match locale {
            PdfLocale::Fr => (
                "Prescription relative au traitement de l’affection de longue durée reconnue"
                    .to_string(),
                "A l’issue du diagnostic et bilan initial podologique :".to_string(),
                format!("Patient diabétique à risque podologique de grade : {grade}"),
                format!("Prescription de soins à {care_location} de prévention"),
                format!("Nombre de séances annuelles : {sessions}"),
            ),
            PdfLocale::En => {
                let loc_en = if care_location.eq_ignore_ascii_case("CABINET") {
                    "OFFICE"
                } else {
                    "HOME"
                };
                (
                    "Prescription for the treatment of a recognized long-term condition"
                        .to_string(),
                    "Following initial podological diagnosis and assessment:".to_string(),
                    format!("Diabetic patient at podological risk grade: {grade}"),
                    format!("Preventive care prescription at {loc_en}"),
                    format!("Number of annual sessions: {sessions}"),
                )
            }
        };

        let mut y = pdf.y();
        y = draw_wrapped_block(&mut pdf, MARGIN_X, y, CONTENT_WIDTH, &l1, heading_style);
        y += 6.0;
        y = draw_wrapped_block(&mut pdf, MARGIN_X, y, CONTENT_WIDTH, &l2, body_style);
        y += 4.0;
        y = draw_wrapped_block(&mut pdf, MARGIN_X, y, CONTENT_WIDTH, &l3, heading_style);
        y += 4.0;
        y = draw_wrapped_block(&mut pdf, MARGIN_X, y, CONTENT_WIDTH, &l4, body_style);
        y += 4.0;
        y = draw_wrapped_block(&mut pdf, MARGIN_X, y, CONTENT_WIDTH, &l5, heading_style);
        pdf.advance_to_at_least(y + 14.0);
    } else {
        let text = match locale {
            PdfLocale::Fr => "Une paire d’orthèses plantaires",
            PdfLocale::En => "One pair of orthopedic insoles",
        };
        let start_y = pdf.y();
        let next_y = draw_wrapped_block(
            &mut pdf,
            MARGIN_X,
            start_y,
            CONTENT_WIDTH,
            text,
            heading_style,
        );
        pdf.advance_to_at_least(next_y + 14.0);
    }

    if let Some(note) = rx.note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let note_label = match locale {
            PdfLocale::Fr => "Note :",
            PdfLocale::En => "Note:",
        };
        let note_style = WrappedTextStyle {
            font_size: 9.8,
            bold: false,
            rgb: (0.25, 0.28, 0.34),
            line_height: 14.0,
        };
        pdf.draw_text(MARGIN_X, pdf.y(), note_label, 9.8, true, (0.20, 0.23, 0.28));
        pdf.advance_y(14.0);
        let start_y = pdf.y();
        let next_y =
            draw_wrapped_block(&mut pdf, MARGIN_X, start_y, CONTENT_WIDTH, note, note_style);
        pdf.advance_to_at_least(next_y + 16.0);
    }

    pdf.advance_y(18.0);
    draw_signature_block(&mut pdf, off, data.signature.as_ref(), locale);

    pdf.finish(title)
}
