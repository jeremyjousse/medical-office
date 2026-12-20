use super::builder::{
    format_eur, format_slip_date, wrap_text, PdfBuilder, PdfLocale, CONTENT_WIDTH, MARGIN_X,
    PAGE_WIDTH,
};
use crate::models::{
    normalize_rails_date, BankDepositDetail, PaymentListingFilter, PaymentListingResult,
    PaymentTypeTotal, PaymentView,
};
use std::fmt::Write as _;

pub(super) fn payment_type_label(payment_type: Option<i64>, locale: PdfLocale) -> &'static str {
    match (locale, payment_type) {
        (PdfLocale::Fr, Some(1)) => "Chèque",
        (PdfLocale::Fr, Some(2)) => "Carte bancaire",
        (PdfLocale::Fr, Some(3)) => "Espèces",
        (PdfLocale::Fr, Some(4)) => "Virement bancaire",
        (PdfLocale::En, Some(1)) => "Check",
        (PdfLocale::En, Some(2)) => "Credit card",
        (PdfLocale::En, Some(3)) => "Cash",
        (PdfLocale::En, Some(4)) => "Bank account transfer",
        _ => "—",
    }
}

fn format_treatment_label(p: &PaymentView) -> String {
    let name = [
        p.patient_last_name.as_deref().unwrap_or("").trim(),
        p.patient_first_name.as_deref().unwrap_or("").trim(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ");

    let t_date = p
        .treatment_date
        .as_deref()
        .and_then(normalize_rails_date)
        .unwrap_or_default();
    let t_info = [
        p.treatment_type_name.as_deref().unwrap_or("").trim(),
        t_date.as_str(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ");

    if !name.is_empty() && !t_info.is_empty() {
        format!("{name} ({t_info})")
    } else if !name.is_empty() {
        name
    } else if !t_info.is_empty() {
        t_info
    } else if let Some(id) = p.medical_treatment_id {
        format!("#{id}")
    } else {
        "—".to_string()
    }
}

#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "Sequential A4 PDF layout for bank deposit header, check table, and total footer"
)]
pub fn build_bank_deposit_pdf(detail: &BankDepositDetail, locale: PdfLocale) -> Vec<u8> {
    let mut pdf = PdfBuilder::new();
    let dep = &detail.deposit;
    let off = &detail.office;

    let title = match locale {
        PdfLocale::Fr => "Bordereau de remise en banque",
        PdfLocale::En => "Bank Deposit Slip",
    };

    pdf.draw_text(
        MARGIN_X,
        pdf.y() + 12.0,
        title,
        16.0,
        true,
        (0.10, 0.12, 0.16),
    );
    pdf.advance_y(22.0);
    pdf.draw_line(
        MARGIN_X,
        pdf.y(),
        PAGE_WIDTH - MARGIN_X,
        pdf.y(),
        0.75,
        (0.82, 0.85, 0.89),
    );
    pdf.advance_y(16.0);

    if let Some(name) = off.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        pdf.draw_text(
            MARGIN_X,
            pdf.y() + 10.0,
            name,
            11.0,
            true,
            (0.10, 0.12, 0.16),
        );
        pdf.advance_y(15.0);
    }
    if let Some(addr) = off
        .address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        pdf.draw_text(
            MARGIN_X,
            pdf.y() + 9.0,
            addr,
            10.0,
            false,
            (0.20, 0.23, 0.28),
        );
        pdf.advance_y(14.0);
    }
    let city_line = [
        off.postal_code.as_deref().unwrap_or("").trim(),
        off.city.as_deref().unwrap_or("").trim(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    if !city_line.is_empty() {
        pdf.draw_text(
            MARGIN_X,
            pdf.y() + 9.0,
            &city_line,
            10.0,
            false,
            (0.20, 0.23, 0.28),
        );
        pdf.advance_y(14.0);
    }
    pdf.advance_y(8.0);

    let bank_name = dep
        .bank_account_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("—");
    pdf.draw_text(
        MARGIN_X,
        pdf.y() + 10.0,
        bank_name,
        10.5,
        true,
        (0.10, 0.12, 0.16),
    );
    pdf.advance_y(15.0);

    let acct_prefix = match locale {
        PdfLocale::Fr => "Compte n° : ",
        PdfLocale::En => "Account no.: ",
    };
    let acct_num = dep
        .bank_account_number
        .map_or_else(|| "—".to_string(), |n| n.to_string());
    pdf.draw_text(
        MARGIN_X,
        pdf.y() + 9.0,
        &format!("{acct_prefix}{acct_num}"),
        10.0,
        false,
        (0.20, 0.23, 0.28),
    );
    pdf.advance_y(22.0);

    let raw_date = dep.deposit_date.as_deref().or(dep.created_at.as_deref());
    let formatted_date = format_slip_date(raw_date, locale);
    let city = off.city.as_deref().unwrap_or("").trim();
    let date_line = match (locale, city.is_empty()) {
        (_, true) => formatted_date,
        (PdfLocale::Fr, false) => format!("{city} le {formatted_date}"),
        (PdfLocale::En, false) => format!("{city}, {formatted_date}"),
    };
    pdf.draw_text(
        MARGIN_X,
        pdf.y() + 9.0,
        &date_line,
        10.0,
        false,
        (0.15, 0.18, 0.22),
    );
    pdf.advance_y(22.0);

    let dep_number = dep.number.map_or_else(String::new, |n| n.to_string());
    let number_line = match locale {
        PdfLocale::Fr => format!("Remise de chèque n° {dep_number}"),
        PdfLocale::En => format!("Check deposit no. {dep_number}"),
    };
    pdf.draw_text(
        MARGIN_X,
        pdf.y() + 10.0,
        &number_line,
        10.5,
        true,
        (0.10, 0.12, 0.16),
    );
    pdf.advance_y(15.0);

    let count_line = match locale {
        PdfLocale::Fr => format!("Nb. chèques {}", detail.checks.len()),
        PdfLocale::En => format!("No. of checks: {}", detail.checks.len()),
    };
    pdf.draw_text(
        MARGIN_X,
        pdf.y() + 10.0,
        &count_line,
        10.5,
        true,
        (0.10, 0.12, 0.16),
    );
    pdf.advance_y(20.0);

    let col_widths = [76.0, 154.0, 114.0, 96.0, CONTENT_WIDTH - 440.0];
    let col_x = [
        MARGIN_X,
        MARGIN_X + col_widths[0],
        MARGIN_X + col_widths[0] + col_widths[1],
        MARGIN_X + col_widths[0] + col_widths[1] + col_widths[2],
        MARGIN_X + CONTENT_WIDTH,
    ];
    let headers = match locale {
        PdfLocale::Fr => [
            "Payé le",
            "Titulaire du compte",
            "Banque",
            "Numéro de chèque",
            "Montant",
        ],
        PdfLocale::En => [
            "Paid at",
            "Account owner",
            "Bank name",
            "Check number",
            "Amount",
        ],
    };

    let draw_table_header = |b: &mut PdfBuilder| {
        let h = 22.0;
        b.draw_table_header_band(h);
        let text_y = b.y() + 14.5;
        b.draw_text(
            col_x[0] + 5.0,
            text_y,
            headers[0],
            8.5,
            true,
            (0.18, 0.21, 0.26),
        );
        b.draw_text(
            col_x[1] + 5.0,
            text_y,
            headers[1],
            8.5,
            true,
            (0.18, 0.21, 0.26),
        );
        b.draw_text(
            col_x[2] + 5.0,
            text_y,
            headers[2],
            8.5,
            true,
            (0.18, 0.21, 0.26),
        );
        b.draw_text(
            col_x[3] + 5.0,
            text_y,
            headers[3],
            8.5,
            true,
            (0.18, 0.21, 0.26),
        );
        b.draw_text_right(
            col_x[4] - 5.0,
            text_y,
            headers[4],
            8.5,
            true,
            (0.18, 0.21, 0.26),
        );
        b.advance_y(h);
    };

    draw_table_header(&mut pdf);

    let font_size = 9.0;
    let line_height = 12.0;
    for chk in &detail.checks {
        let paid_at = format_slip_date(chk.paid_at.as_deref(), locale);
        let owner = chk.account_owner.as_deref().unwrap_or("—");
        let chk_bank = chk.bank_name.as_deref().unwrap_or("—");
        let chk_num = chk.check_number.as_deref().unwrap_or("—");
        let amount = format_eur(chk.amount.map(|d| d.0));

        let owner_lines = wrap_text(owner, col_widths[1] - 10.0, font_size, false);
        let bank_lines = wrap_text(chk_bank, col_widths[2] - 10.0, font_size, false);
        let num_lines = wrap_text(chk_num, col_widths[3] - 10.0, font_size, false);

        let max_lines = owner_lines
            .len()
            .max(bank_lines.len())
            .max(num_lines.len())
            .max(1);
        #[expect(
            clippy::cast_precision_loss,
            reason = "Wrapped line counts per table cell are small positive integers"
        )]
        let row_h = (max_lines as f64) * line_height + 8.0;

        pdf.ensure_space(row_h, &mut |b| draw_table_header(b));

        let base_y = pdf.y() + 13.0;
        pdf.draw_text(
            col_x[0] + 5.0,
            base_y,
            &paid_at,
            font_size,
            false,
            (0.15, 0.18, 0.22),
        );
        for (i, line) in owner_lines.iter().enumerate() {
            #[expect(
                clippy::cast_precision_loss,
                reason = "Wrapped line indices are small positive integers"
            )]
            let y = base_y + (i as f64) * line_height;
            pdf.draw_text(
                col_x[1] + 5.0,
                y,
                line,
                font_size,
                false,
                (0.15, 0.18, 0.22),
            );
        }
        for (i, line) in bank_lines.iter().enumerate() {
            #[expect(
                clippy::cast_precision_loss,
                reason = "Wrapped line indices are small positive integers"
            )]
            let y = base_y + (i as f64) * line_height;
            pdf.draw_text(
                col_x[2] + 5.0,
                y,
                line,
                font_size,
                false,
                (0.15, 0.18, 0.22),
            );
        }
        for (i, line) in num_lines.iter().enumerate() {
            #[expect(
                clippy::cast_precision_loss,
                reason = "Wrapped line indices are small positive integers"
            )]
            let y = base_y + (i as f64) * line_height;
            pdf.draw_text(
                col_x[3] + 5.0,
                y,
                line,
                font_size,
                false,
                (0.15, 0.18, 0.22),
            );
        }
        pdf.draw_text_right(
            col_x[4] - 5.0,
            base_y,
            &amount,
            font_size,
            false,
            (0.15, 0.18, 0.22),
        );

        pdf.advance_y(row_h);
        pdf.draw_line(
            MARGIN_X,
            pdf.y(),
            MARGIN_X + CONTENT_WIDTH,
            pdf.y(),
            0.4,
            (0.88, 0.90, 0.93),
        );
    }

    pdf.ensure_space(34.0, &mut |_| {});
    pdf.advance_y(22.0);
    let total_text = format!("Total {}", format_eur(dep.amount.map(|d| d.0)));
    pdf.draw_text_right(
        MARGIN_X + CONTENT_WIDTH,
        pdf.y(),
        &total_text,
        15.0,
        true,
        (0.08, 0.10, 0.14),
    );

    pdf.finish(title)
}

fn format_totals_summary(
    prefix: &str,
    total_amount: f64,
    totals_by_type: &[PaymentTypeTotal],
    locale: PdfLocale,
) -> String {
    let all_label = match locale {
        PdfLocale::Fr => "Tous",
        PdfLocale::En => "All",
    };
    let mut s = format!(
        "{prefix} — {all_label} : {}",
        format_eur(Some(total_amount))
    );
    for tt in totals_by_type {
        let label = payment_type_label(Some(tt.payment_type), locale);
        let _ = write!(s, " · {label} : {}", format_eur(Some(tt.amount)));
    }
    s
}

#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "Sequential A4 PDF layout for payment listing header, day groups, and grand totals"
)]
pub fn build_payment_listing_pdf(
    listing: &PaymentListingResult,
    filter: &PaymentListingFilter,
    locale: PdfLocale,
) -> Vec<u8> {
    let mut pdf = PdfBuilder::new();
    let title = match locale {
        PdfLocale::Fr => "Listing des paiements",
        PdfLocale::En => "Payment listing",
    };

    pdf.draw_text(
        MARGIN_X,
        pdf.y() + 12.0,
        title,
        16.0,
        true,
        (0.10, 0.12, 0.16),
    );
    pdf.advance_y(20.0);

    let from = filter
        .paid_at_gteq
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let to = filter
        .paid_at_lteq
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let period_str = match (locale, from, to) {
        (PdfLocale::Fr, Some(f), Some(t)) => format!("Période : du {f} au {t}"),
        (PdfLocale::Fr, Some(f), None) => format!("Période : à partir du {f}"),
        (PdfLocale::Fr, None, Some(t)) => format!("Période : jusqu'au {t}"),
        (PdfLocale::Fr, None, None) => "Période : toutes les dates".to_string(),
        (PdfLocale::En, Some(f), Some(t)) => format!("Period: {f} to {t}"),
        (PdfLocale::En, Some(f), None) => format!("Period: from {f}"),
        (PdfLocale::En, None, Some(t)) => format!("Period: until {t}"),
        (PdfLocale::En, None, None) => "Period: all dates".to_string(),
    };
    let type_str = match (locale, filter.payment_type) {
        (PdfLocale::Fr, Some(pt)) => format!("Type : {}", payment_type_label(Some(pt), locale)),
        (PdfLocale::Fr, None) => "Type : tous les types".to_string(),
        (PdfLocale::En, Some(pt)) => format!("Type: {}", payment_type_label(Some(pt), locale)),
        (PdfLocale::En, None) => "Type: all types".to_string(),
    };
    let count_str = match locale {
        PdfLocale::Fr => format!("{} / {} paiement(s)", listing.filtered_total, listing.total),
        PdfLocale::En => format!("{} / {} payment(s)", listing.filtered_total, listing.total),
    };
    let subtitle = format!("{period_str}  ·  {type_str}  ·  {count_str}");
    pdf.draw_text(
        MARGIN_X,
        pdf.y() + 9.0,
        &subtitle,
        8.5,
        false,
        (0.40, 0.44, 0.50),
    );
    pdf.advance_y(14.0);
    pdf.draw_line(
        MARGIN_X,
        pdf.y(),
        PAGE_WIDTH - MARGIN_X,
        pdf.y(),
        0.75,
        (0.82, 0.85, 0.89),
    );
    pdf.advance_y(12.0);

    let col_widths = [255.0, 75.0, 105.0, CONTENT_WIDTH - 435.0];
    let col_x = [
        MARGIN_X,
        MARGIN_X + col_widths[0],
        MARGIN_X + col_widths[0] + col_widths[1],
        MARGIN_X + CONTENT_WIDTH,
    ];
    let headers = match locale {
        PdfLocale::Fr => ["Soin médical", "Payé le", "Type", "Montant"],
        PdfLocale::En => ["Medical treatment", "Paid at", "Type", "Amount"],
    };

    let draw_table_header = |b: &mut PdfBuilder| {
        let h = 22.0;
        b.draw_table_header_band(h);
        let text_y = b.y() + 14.5;
        b.draw_text(
            col_x[0] + 5.0,
            text_y,
            headers[0],
            8.5,
            true,
            (0.18, 0.21, 0.26),
        );
        b.draw_text(
            col_x[1] + 5.0,
            text_y,
            headers[1],
            8.5,
            true,
            (0.18, 0.21, 0.26),
        );
        b.draw_text(
            col_x[2] + 5.0,
            text_y,
            headers[2],
            8.5,
            true,
            (0.18, 0.21, 0.26),
        );
        b.draw_text_right(
            col_x[3] - 5.0,
            text_y,
            headers[3],
            8.5,
            true,
            (0.18, 0.21, 0.26),
        );
        b.advance_y(h);
    };

    draw_table_header(&mut pdf);

    if listing.days.is_empty() {
        let empty_msg = match locale {
            PdfLocale::Fr => "Aucun enregistrement trouvé.",
            PdfLocale::En => "No records found.",
        };
        pdf.draw_text(
            MARGIN_X + 5.0,
            pdf.y() + 20.0,
            empty_msg,
            9.5,
            false,
            (0.45, 0.48, 0.52),
        );
        return pdf.finish(title);
    }

    let font_size = 8.8;
    let line_height = 11.5;

    for day in &listing.days {
        for item in &day.payments {
            let label = format_treatment_label(item);
            let paid_at = item
                .paid_at
                .as_deref()
                .map_or_else(String::new, |s| s.chars().take(10).collect::<String>());
            let ptype = payment_type_label(item.payment_type, locale);
            let amount = format_eur(item.amount.map(|d| d.0));

            let label_lines = wrap_text(&label, col_widths[0] - 10.0, font_size, false);
            #[expect(
                clippy::cast_precision_loss,
                reason = "Wrapped line counts per table row are small positive integers"
            )]
            let row_h = (label_lines.len().max(1) as f64) * line_height + 7.0;

            pdf.ensure_space(row_h, &mut |b| draw_table_header(b));

            let base_y = pdf.y() + 12.5;
            for (i, line) in label_lines.iter().enumerate() {
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "Wrapped line indices are small positive integers"
                )]
                let y = base_y + (i as f64) * line_height;
                pdf.draw_text(
                    col_x[0] + 5.0,
                    y,
                    line,
                    font_size,
                    false,
                    (0.15, 0.18, 0.22),
                );
            }
            pdf.draw_text(
                col_x[1] + 5.0,
                base_y,
                &paid_at,
                font_size,
                false,
                (0.15, 0.18, 0.22),
            );
            pdf.draw_text(
                col_x[2] + 5.0,
                base_y,
                ptype,
                font_size,
                false,
                (0.15, 0.18, 0.22),
            );
            pdf.draw_text_right(
                col_x[3] - 5.0,
                base_y,
                &amount,
                font_size,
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

        let day_prefix = match locale {
            PdfLocale::Fr => format!("Total du jour ({})", day.date),
            PdfLocale::En => format!("Day total ({})", day.date),
        };
        let day_summary =
            format_totals_summary(&day_prefix, day.total_amount, &day.totals_by_type, locale);
        let summary_lines = wrap_text(&day_summary, CONTENT_WIDTH - 12.0, 8.5, true);
        #[expect(
            clippy::cast_precision_loss,
            reason = "Summary line count is a small positive integer"
        )]
        let summary_h = (summary_lines.len().max(1) as f64) * 11.5 + 8.0;

        pdf.ensure_space(summary_h, &mut |b| draw_table_header(b));
        pdf.fill_rect(
            MARGIN_X,
            pdf.y(),
            CONTENT_WIDTH,
            summary_h,
            (0.955, 0.963, 0.975),
        );
        for (i, line) in summary_lines.iter().enumerate() {
            #[expect(
                clippy::cast_precision_loss,
                reason = "Summary line index is a small positive integer"
            )]
            let y = pdf.y() + 13.0 + (i as f64) * 11.5;
            pdf.draw_text_right(
                MARGIN_X + CONTENT_WIDTH - 6.0,
                y,
                line,
                8.5,
                true,
                (0.15, 0.18, 0.22),
            );
        }
        pdf.advance_y(summary_h);
        pdf.draw_line(
            MARGIN_X,
            pdf.y(),
            MARGIN_X + CONTENT_WIDTH,
            pdf.y(),
            0.5,
            (0.82, 0.85, 0.89),
        );
    }

    if listing.filtered_total > 0 {
        let grand_prefix = match locale {
            PdfLocale::Fr => "Total général",
            PdfLocale::En => "Grand total",
        };
        let grand_summary = format_totals_summary(
            grand_prefix,
            listing.grand_total_amount,
            &listing.grand_totals_by_type,
            locale,
        );
        let grand_lines = wrap_text(&grand_summary, CONTENT_WIDTH - 12.0, 9.5, true);
        #[expect(
            clippy::cast_precision_loss,
            reason = "Grand summary line count is a small positive integer"
        )]
        let grand_h = (grand_lines.len().max(1) as f64) * 12.5 + 10.0;

        pdf.ensure_space(grand_h + 4.0, &mut |b| draw_table_header(b));
        pdf.advance_y(4.0);
        pdf.fill_rect(
            MARGIN_X,
            pdf.y(),
            CONTENT_WIDTH,
            grand_h,
            (0.89, 0.91, 0.94),
        );
        for (i, line) in grand_lines.iter().enumerate() {
            #[expect(
                clippy::cast_precision_loss,
                reason = "Grand summary line index is a small positive integer"
            )]
            let y = pdf.y() + 14.5 + (i as f64) * 12.5;
            pdf.draw_text_right(
                MARGIN_X + CONTENT_WIDTH - 6.0,
                y,
                line,
                9.5,
                true,
                (0.08, 0.10, 0.14),
            );
        }
        pdf.advance_y(grand_h);
    }

    pdf.finish(title)
}
