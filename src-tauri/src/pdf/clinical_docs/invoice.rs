use super::super::builder::{
    format_eur, format_slip_date, wrap_text, PdfBuilder, PdfLocale, CONTENT_WIDTH, MARGIN_X,
};
use super::super::reports::payment_type_label;
use super::{
    draw_document_top_header, draw_office_and_patient_header, draw_signature_block,
    format_place_and_date, TreatmentInvoiceData,
};
use crate::models::{from_cents, to_cents, MedicalTreatmentView, Payment};

fn treatment_location_label(location_id: Option<i64>, locale: PdfLocale) -> &'static str {
    match (locale, location_id) {
        (PdfLocale::Fr, Some(1)) => "Cabinet",
        (PdfLocale::Fr, Some(2)) => "Domicile",
        (PdfLocale::En, Some(1)) => "Office",
        (PdfLocale::En, Some(2)) => "Home",
        _ => "—",
    }
}

fn draw_treatment_row_table(
    pdf: &mut PdfBuilder,
    tr: &MedicalTreatmentView,
    date_formatted: &str,
    locale: PdfLocale,
) {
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
    for (col_idx, &header) in tr_headers[..3].iter().enumerate() {
        pdf.draw_text(
            tr_col_x[col_idx] + 5.0,
            header_y,
            header,
            8.5,
            true,
            (0.18, 0.21, 0.26),
        );
    }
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
        date_formatted
    };
    let tr_loc = treatment_location_label(tr.location_id, locale);
    let tr_price = format_eur(tr.price.map(|p| p.0));

    let type_lines = wrap_text(type_name, tr_col_widths[0] - 10.0, 9.5, false);
    #[expect(
        clippy::cast_precision_loss,
        reason = "Wrapped line count in treatment cell is a small positive integer"
    )]
    let tr_row_h = (type_lines.len().max(1) as f64) * 12.5 + 10.0;
    let base_y = pdf.y() + 13.5;

    for (i, line) in type_lines.iter().enumerate() {
        #[expect(
            clippy::cast_precision_loss,
            reason = "Wrapped line index is a small positive integer"
        )]
        let y = base_y + (i as f64) * 12.5;
        pdf.draw_text(tr_col_x[0] + 5.0, y, line, 9.5, false, (0.15, 0.18, 0.22));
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
}

fn draw_payment_table_row(
    pdf: &mut PdfBuilder,
    pay: &Payment,
    pay_col_x: &[f64; 3],
    locale: PdfLocale,
) {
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

    pdf.advance_y(20.0);
    pdf.draw_line(
        MARGIN_X,
        pdf.y(),
        MARGIN_X + CONTENT_WIDTH,
        pdf.y(),
        0.35,
        (0.90, 0.92, 0.94),
    );
}

fn draw_payments_table(pdf: &mut PdfBuilder, payments: &[Payment], locale: PdfLocale) {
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

    if payments.is_empty() {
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
        return;
    }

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

    draw_pay_header(pdf);

    for pay in payments {
        pdf.ensure_space(20.0, &mut |b| draw_pay_header(b));
        draw_payment_table_row(pdf, pay, &pay_col_x, locale);
    }
    pdf.advance_y(16.0);
}

fn draw_totals_summary_box(
    pdf: &mut PdfBuilder,
    price_cents: i64,
    paid_cents: i64,
    locale: PdfLocale,
) {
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
}

#[must_use]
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
    draw_treatment_row_table(&mut pdf, tr, &date_formatted, locale);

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

    draw_payments_table(&mut pdf, &data.payments, locale);

    let price_cents = tr.price.map_or(0, |p| to_cents(p.0));
    let paid_cents: i64 = data
        .payments
        .iter()
        .filter_map(|p| p.amount.map(|a| to_cents(a.0)))
        .sum();
    draw_totals_summary_box(&mut pdf, price_cents, paid_cents, locale);

    if data.signature.is_some() {
        draw_signature_block(&mut pdf, off, data.signature.as_ref(), locale);
    }

    pdf.finish(title)
}
