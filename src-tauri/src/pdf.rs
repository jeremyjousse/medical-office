use crate::commands::bank_deposits::BankDepositDetail;
use crate::commands::patients::PatientView;
use crate::commands::payments::{
    PaymentListingFilter, PaymentListingResult, PaymentTypeTotal, PaymentView,
};
use crate::commands::treatments::MedicalTreatmentView;
use crate::error::AppError;
use crate::models::{
    from_cents, normalize_rails_date, parse_rails_date, to_cents, Office, Payment,
};
use chrono::Datelike;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const PAGE_WIDTH: f64 = 595.28; // A4 width in pt
const PAGE_HEIGHT: f64 = 841.89; // A4 height in pt
const MARGIN_X: f64 = 40.0;
const MARGIN_TOP: f64 = 42.0;
const MARGIN_BOTTOM: f64 = 44.0;
const CONTENT_WIDTH: f64 = PAGE_WIDTH - 2.0 * MARGIN_X;
const MAX_CONTENT_Y: f64 = PAGE_HEIGHT - MARGIN_BOTTOM;

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfLocale {
    En,
    Fr,
}

impl PdfLocale {
    pub fn from_opt(raw: Option<&str>) -> Self {
        match raw.map(str::trim) {
            Some(s) if s.eq_ignore_ascii_case("fr") => Self::Fr,
            _ => Self::En,
        }
    }
}

/// Encode a UTF-8 string into Windows-1252 (PDF WinAnsiEncoding) bytes without HTML entity fallbacks.
pub fn encode_winansi(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for ch in s.chars() {
        let code = ch as u32;
        let byte = match ch {
            '\u{0020}'..='\u{007E}' => code as u8,
            '\u{00A0}'..='\u{00FF}' => code as u8,
            '\u{20AC}' => 0x80, // €
            '\u{201A}' => 0x82, // ‚
            '\u{0192}' => 0x83, // ƒ
            '\u{201E}' => 0x84, // „
            '\u{2026}' => 0x85, // …
            '\u{2020}' => 0x86, // †
            '\u{2021}' => 0x87, // ‡
            '\u{02C6}' => 0x88, // ˆ
            '\u{2030}' => 0x89, // ‰
            '\u{0160}' => 0x8A, // Š
            '\u{2039}' => 0x8B, // ‹
            '\u{0152}' => 0x8C, // Œ
            '\u{017D}' => 0x8E, // Ž
            '\u{2018}' => 0x91, // ‘
            '\u{2019}' => 0x92, // ’
            '\u{201C}' => 0x93, // “
            '\u{201D}' => 0x94, // ”
            '\u{2022}' => 0x95, // •
            '\u{2013}' => 0x96, // –
            '\u{2014}' => 0x97, // —
            '\u{02DC}' => 0x98, // ˜
            '\u{2122}' => 0x99, // ™
            '\u{0161}' => 0x9A, // š
            '\u{203A}' => 0x9B, // ›
            '\u{0153}' => 0x9C, // œ
            '\u{017E}' => 0x9E, // ž
            '\u{0178}' => 0x9F, // Ÿ
            '\u{202F}' | '\t' | '\n' | '\r' => b' ',
            _ => b'?',
        };
        out.push(byte);
    }
    out
}

fn encode_hex_inner(s: &str) -> String {
    let bytes = encode_winansi(s);
    let mut hex = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(hex, "{b:02X}");
    }
    hex
}

fn to_pdf_hex(s: &str) -> String {
    format!("<{}>", encode_hex_inner(s))
}

fn winansi_glyph_width(byte: u8, bold: bool) -> u16 {
    // Map WinAnsi Latin-1/CP1252 extended bytes to approximate base ASCII glyph widths.
    let ascii = match byte {
        0x80 => b'E', // € (same 556 width as digits/E in Helvetica)
        0x85 => b'M', // …
        0x8A => b'S', // Š
        0x8C => b'W', // Œ
        0x8E => b'Z', // Ž
        0x91 | 0x92 => b'\'',
        0x93 | 0x94 => b'"',
        0x95 => b'o',        // •
        0x96 => b'n',        // –
        0x97 => return 1000, // —
        0x9A => b's',        // š
        0x9C => b'w',        // œ
        0x9E => b'z',        // ž
        0x9F => b'Y',        // Ÿ
        0xA0 => b' ',
        0xAB | 0xBB => b'o', // « »
        0xB0 => b' ',        // °
        0xB7 => b'.',        // ·
        0xC0..=0xC5 => b'A',
        0xC6 => b'W', // Æ
        0xC7 => b'C', // Ç
        0xC8..=0xCB => b'E',
        0xCC..=0xCF => b'I',
        0xD0 => b'D',
        0xD1 => b'N',
        0xD2..=0xD6 | 0xD8 => b'O',
        0xD9..=0xDC => b'U',
        0xDD => b'Y',
        0xDF => b's', // ß
        0xE0..=0xE5 => b'a',
        0xE6 => b'w', // æ
        0xE7 => b'c', // ç
        0xE8..=0xEB => b'e',
        0xEC..=0xEF => b'i',
        0xF1 => b'n',
        0xF2..=0xF6 | 0xF8 => b'o',
        0xF9..=0xFC => b'u',
        0xFD | 0xFF => b'y',
        0x20..=0x7E => byte,
        _ => b'n',
    };

    if bold {
        match ascii {
            b' ' | b'!' | b',' | b'.' | b'/' | b';' | b'I' | b'i' | b'j' | b'l' => 278,
            b'\'' | b'|' => 238,
            b'(' | b')' | b'-' | b':' | b'[' | b']' | b'f' | b't' => 333,
            b'r' => 389,
            b'"' => 474,
            b'#'
            | b'$'
            | b'0'..=b'9'
            | b'?'
            | b'c'
            | b'g'
            | b'k'
            | b's'
            | b'v'
            | b'x'
            | b'y'
            | b'z' => 556,
            b'+' | b'<' | b'=' | b'>' | b'~' => 584,
            b'E' | b'F' | b'J' | b'L' | b'S' | b'T' | b'Z' | b'a' | b'b' | b'd' | b'e' | b'h'
            | b'n' | b'o' | b'p' | b'q' | b'u' => 611,
            b'A' | b'B' | b'C' | b'D' | b'H' | b'K' | b'N' | b'P' | b'R' | b'U' | b'V' | b'X'
            | b'Y' => 722,
            b'&' => 722,
            b'G' | b'O' | b'Q' | b'w' => 778,
            b'M' | b'm' => 889,
            b'%' => 889,
            b'W' => 944,
            b'@' => 975,
            _ => 556,
        }
    } else {
        match ascii {
            b'\'' => 191,
            b'i' | b'j' | b'l' => 222,
            b'|' => 260,
            b' ' | b'!' | b',' | b'.' | b'/' | b':' | b';' | b'I' | b'[' | b'\\' | b']' | b'f'
            | b't' => 278,
            b'(' | b')' | b'-' | b'r' => 333,
            b'{' | b'}' => 334,
            b'"' => 355,
            b'*' => 389,
            b'^' => 469,
            b'J' | b'c' | b'k' | b's' | b'v' | b'x' | b'y' | b'z' => 500,
            b'#'
            | b'$'
            | b'0'..=b'9'
            | b'?'
            | b'L'
            | b'_'
            | b'a'
            | b'b'
            | b'd'
            | b'e'
            | b'g'
            | b'h'
            | b'n'
            | b'o'
            | b'p'
            | b'q'
            | b'u' => 556,
            b'+' | b'<' | b'=' | b'>' | b'~' => 584,
            b'F' | b'T' | b'Z' => 611,
            b'&' | b'A' | b'B' | b'E' | b'K' | b'P' | b'S' | b'V' | b'X' | b'Y' => 667,
            b'C' | b'D' | b'H' | b'N' | b'R' | b'U' | b'w' => 722,
            b'G' | b'O' | b'Q' => 778,
            b'M' | b'm' => 833,
            b'%' => 889,
            b'W' => 944,
            b'@' => 1015,
            _ => 556,
        }
    }
}

fn text_width(text: &str, font_size: f64, bold: bool) -> f64 {
    let bytes = encode_winansi(text);
    let total_units: u32 = bytes
        .into_iter()
        .map(|b| u32::from(winansi_glyph_width(b, bold)))
        .sum();
    (f64::from(total_units) / 1000.0) * font_size
}

fn wrap_text(text: &str, max_width: f64, font_size: f64, bold: bool) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return vec![String::new()];
    }

    let mut lines = Vec::new();
    let mut current = String::new();

    for word in trimmed.split(' ').filter(|w| !w.is_empty()) {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };

        if text_width(&candidate, font_size, bold) <= max_width {
            current = candidate;
            continue;
        }

        if !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }

        if text_width(word, font_size, bold) <= max_width {
            current = word.to_string();
        } else {
            // Single oversized token: split by character so it never overflows the column.
            let mut chunk = String::new();
            for ch in word.chars() {
                let mut next = chunk.clone();
                next.push(ch);
                if text_width(&next, font_size, bold) <= max_width || chunk.is_empty() {
                    chunk = next;
                } else {
                    lines.push(chunk);
                    chunk = ch.to_string();
                }
            }
            current = chunk;
        }
    }

    if !current.is_empty() {
        lines.push(current);
    }

    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

struct PdfBuilder {
    pages: Vec<String>,
    current_page: usize,
    cursor_y: f64,
}

impl PdfBuilder {
    fn new() -> Self {
        Self {
            pages: vec![String::new()],
            current_page: 0,
            cursor_y: MARGIN_TOP,
        }
    }

    fn new_page(&mut self) {
        self.pages.push(String::new());
        self.current_page = self.pages.len() - 1;
        self.cursor_y = MARGIN_TOP;
    }

    fn ensure_space<F>(&mut self, needed_height: f64, on_new_page: &mut F)
    where
        F: FnMut(&mut Self),
    {
        if self.cursor_y + needed_height > MAX_CONTENT_Y {
            self.new_page();
            on_new_page(self);
        }
    }

    fn stream(&mut self) -> &mut String {
        &mut self.pages[self.current_page]
    }

    fn draw_text(
        &mut self,
        x: f64,
        top_y: f64,
        text: &str,
        font_size: f64,
        bold: bool,
        rgb: (f64, f64, f64),
    ) {
        if text.is_empty() {
            return;
        }
        let pdf_y = PAGE_HEIGHT - top_y;
        let font = if bold { "F2" } else { "F1" };
        let hex = to_pdf_hex(text);
        let _ = writeln!(
            self.stream(),
            "BT /{font} {font_size:.2} Tf {:.3} {:.3} {:.3} rg 1 0 0 1 {x:.2} {pdf_y:.2} Tm {hex} Tj ET",
            rgb.0,
            rgb.1,
            rgb.2
        );
    }

    fn draw_text_right(
        &mut self,
        right_x: f64,
        top_y: f64,
        text: &str,
        font_size: f64,
        bold: bool,
        rgb: (f64, f64, f64),
    ) {
        let w = text_width(text, font_size, bold);
        self.draw_text(right_x - w, top_y, text, font_size, bold, rgb);
    }

    fn draw_line(
        &mut self,
        x1: f64,
        top_y1: f64,
        x2: f64,
        top_y2: f64,
        width: f64,
        rgb: (f64, f64, f64),
    ) {
        let y1 = PAGE_HEIGHT - top_y1;
        let y2 = PAGE_HEIGHT - top_y2;
        let _ = writeln!(
            self.stream(),
            "q {:.3} {:.3} {:.3} RG {width:.2} w {x1:.2} {y1:.2} m {x2:.2} {y2:.2} l S Q",
            rgb.0,
            rgb.1,
            rgb.2
        );
    }

    fn fill_rect(&mut self, x: f64, top_y: f64, w: f64, h: f64, rgb: (f64, f64, f64)) {
        let bottom_y = PAGE_HEIGHT - top_y - h;
        let _ = writeln!(
            self.stream(),
            "q {:.3} {:.3} {:.3} rg {x:.2} {bottom_y:.2} {w:.2} {h:.2} re f Q",
            rgb.0,
            rgb.1,
            rgb.2
        );
    }

    fn draw_table_header_band(&mut self, height: f64) {
        self.fill_rect(
            MARGIN_X,
            self.cursor_y,
            CONTENT_WIDTH,
            height,
            (0.945, 0.957, 0.973),
        );
        self.draw_line(
            MARGIN_X,
            self.cursor_y,
            MARGIN_X + CONTENT_WIDTH,
            self.cursor_y,
            0.5,
            (0.84, 0.87, 0.90),
        );
        self.draw_line(
            MARGIN_X,
            self.cursor_y + height,
            MARGIN_X + CONTENT_WIDTH,
            self.cursor_y + height,
            0.75,
            (0.78, 0.82, 0.86),
        );
    }

    fn finish(mut self, title: &str) -> Vec<u8> {
        let total_pages = self.pages.len();
        for idx in 0..total_pages {
            self.current_page = idx;
            let footer = format!("{} / {}", idx + 1, total_pages);
            self.draw_text_right(
                PAGE_WIDTH - MARGIN_X,
                PAGE_HEIGHT - 22.0,
                &footer,
                8.5,
                false,
                (0.45, 0.48, 0.52),
            );
        }

        // Objects:
        // 1: Catalog
        // 2: Pages
        // 3: Font F1 (Helvetica)
        // 4: Font F2 (Helvetica-Bold)
        // 5: Info
        // 6..: Page + Content pairs
        let mut out = Vec::new();
        out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

        let mut offsets: Vec<usize> = vec![0]; // 1-based object indices; 0 is free entry

        let first_page_obj = 6usize;
        let page_kids: Vec<String> = (0..total_pages)
            .map(|i| format!("{} 0 R", first_page_obj + i * 2))
            .collect();

        push_pdf_obj(
            &mut out,
            &mut offsets,
            1,
            b"<< /Type /Catalog /Pages 2 0 R >>",
        );
        push_pdf_obj(
            &mut out,
            &mut offsets,
            2,
            format!(
                "<< /Type /Pages /Kids [{}] /Count {} >>",
                page_kids.join(" "),
                total_pages
            )
            .as_bytes(),
        );
        push_pdf_obj(
            &mut out,
            &mut offsets,
            3,
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
        );
        push_pdf_obj(
            &mut out,
            &mut offsets,
            4,
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>",
        );
        push_pdf_obj(
            &mut out,
            &mut offsets,
            5,
            format!(
                "<< /Title {} /Producer (Medical Office) >>",
                to_pdf_hex(title)
            )
            .as_bytes(),
        );

        for (i, content) in self.pages.iter().enumerate() {
            let page_obj = first_page_obj + i * 2;
            let content_obj = page_obj + 1;
            let page_dict = format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_WIDTH:.2} {PAGE_HEIGHT:.2}] \
                 /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {content_obj} 0 R >>"
            );
            push_pdf_obj(&mut out, &mut offsets, page_obj, page_dict.as_bytes());

            let content_bytes = content.as_bytes();
            let mut stream_obj = Vec::with_capacity(content_bytes.len() + 64);
            let _ = write!(
                &mut stream_obj,
                "<< /Length {} >>\nstream\n",
                content_bytes.len()
            );
            stream_obj.extend_from_slice(content_bytes);
            stream_obj.extend_from_slice(b"endstream");
            push_pdf_obj(&mut out, &mut offsets, content_obj, &stream_obj);
        }

        let xref_offset = out.len();
        let total_objs = offsets.len();
        let _ = writeln!(out, "xref");
        let _ = writeln!(out, "0 {total_objs}");
        out.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets.iter().skip(1) {
            let line = format!("{offset:010} 00000 n \n");
            out.extend_from_slice(line.as_bytes());
        }
        let trailer = format!(
            "trailer\n<< /Size {total_objs} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n"
        );
        out.extend_from_slice(trailer.as_bytes());
        out
    }
}

fn push_pdf_obj(out: &mut Vec<u8>, offsets: &mut Vec<usize>, obj_id: usize, body: &[u8]) {
    debug_assert_eq!(offsets.len(), obj_id);
    offsets.push(out.len());
    let header = format!("{obj_id} 0 obj\n");
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(body);
    out.extend_from_slice(b"\nendobj\n");
}

pub fn format_eur(amount: Option<f64>) -> String {
    let Some(val) = amount.filter(|v| v.is_finite()) else {
        return "—".to_string();
    };

    let negative = val < 0.0;
    let total_cents = (val.abs() * 100.0).round() as i64;
    if total_cents == 0 {
        return "0,00\u{00A0}€".to_string();
    }

    let euros = total_cents / 100;
    let cents = total_cents % 100;
    let euros_raw = euros.to_string();

    // Group thousands with non-breaking spaces (`1\u{00A0}250,00\u{00A0}€`) so wrapped totals never split amounts.
    let mut grouped = String::with_capacity(euros_raw.len() + euros_raw.len() / 3);
    for (idx, ch) in euros_raw.chars().enumerate() {
        if idx > 0 && (euros_raw.len() - idx).is_multiple_of(3) {
            grouped.push('\u{00A0}');
        }
        grouped.push(ch);
    }

    let sign = if negative { "-" } else { "" };
    format!("{sign}{grouped},{cents:02}\u{00A0}€")
}

pub fn format_slip_date(raw: Option<&str>, locale: PdfLocale) -> String {
    let Some(raw_str) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return String::new();
    };
    let Some(date) = parse_rails_date(raw_str) else {
        return raw_str.to_string();
    };
    let month_name = match (locale, date.month()) {
        (PdfLocale::Fr, 1) => "janv.",
        (PdfLocale::Fr, 2) => "févr.",
        (PdfLocale::Fr, 3) => "mars",
        (PdfLocale::Fr, 4) => "avr.",
        (PdfLocale::Fr, 5) => "mai",
        (PdfLocale::Fr, 6) => "juin",
        (PdfLocale::Fr, 7) => "juil.",
        (PdfLocale::Fr, 8) => "août",
        (PdfLocale::Fr, 9) => "sept.",
        (PdfLocale::Fr, 10) => "oct.",
        (PdfLocale::Fr, 11) => "nov.",
        (PdfLocale::Fr, 12) => "déc.",
        (PdfLocale::En, 1) => "Jan",
        (PdfLocale::En, 2) => "Feb",
        (PdfLocale::En, 3) => "Mar",
        (PdfLocale::En, 4) => "Apr",
        (PdfLocale::En, 5) => "May",
        (PdfLocale::En, 6) => "Jun",
        (PdfLocale::En, 7) => "Jul",
        (PdfLocale::En, 8) => "Aug",
        (PdfLocale::En, 9) => "Sep",
        (PdfLocale::En, 10) => "Oct",
        (PdfLocale::En, 11) => "Nov",
        (PdfLocale::En, 12) => "Dec",
        _ => "",
    };
    format!("{:02} {} {}", date.day(), month_name, date.year())
}

fn payment_type_label(payment_type: Option<i64>, locale: PdfLocale) -> &'static str {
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
        pdf.cursor_y + 12.0,
        title,
        16.0,
        true,
        (0.10, 0.12, 0.16),
    );
    pdf.cursor_y += 22.0;
    pdf.draw_line(
        MARGIN_X,
        pdf.cursor_y,
        PAGE_WIDTH - MARGIN_X,
        pdf.cursor_y,
        0.75,
        (0.82, 0.85, 0.89),
    );
    pdf.cursor_y += 16.0;

    // Office info
    if let Some(name) = off.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        pdf.draw_text(
            MARGIN_X,
            pdf.cursor_y + 10.0,
            name,
            11.0,
            true,
            (0.10, 0.12, 0.16),
        );
        pdf.cursor_y += 15.0;
    }
    if let Some(addr) = off
        .address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        pdf.draw_text(
            MARGIN_X,
            pdf.cursor_y + 9.0,
            addr,
            10.0,
            false,
            (0.20, 0.23, 0.28),
        );
        pdf.cursor_y += 14.0;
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
            pdf.cursor_y + 9.0,
            &city_line,
            10.0,
            false,
            (0.20, 0.23, 0.28),
        );
        pdf.cursor_y += 14.0;
    }
    pdf.cursor_y += 8.0;

    // Bank account info
    let bank_name = dep
        .bank_account_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("—");
    pdf.draw_text(
        MARGIN_X,
        pdf.cursor_y + 10.0,
        bank_name,
        10.5,
        true,
        (0.10, 0.12, 0.16),
    );
    pdf.cursor_y += 15.0;

    let acct_prefix = match locale {
        PdfLocale::Fr => "Compte n° : ",
        PdfLocale::En => "Account no.: ",
    };
    let acct_num = dep
        .bank_account_number
        .map(|n| n.to_string())
        .unwrap_or_else(|| "—".to_string());
    pdf.draw_text(
        MARGIN_X,
        pdf.cursor_y + 9.0,
        &format!("{acct_prefix}{acct_num}"),
        10.0,
        false,
        (0.20, 0.23, 0.28),
    );
    pdf.cursor_y += 22.0;

    // City + date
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
        pdf.cursor_y + 9.0,
        &date_line,
        10.0,
        false,
        (0.15, 0.18, 0.22),
    );
    pdf.cursor_y += 22.0;

    // Deposit number + check count
    let dep_number = dep.number.map(|n| n.to_string()).unwrap_or_default();
    let number_line = match locale {
        PdfLocale::Fr => format!("Remise de chèque n° {dep_number}"),
        PdfLocale::En => format!("Check deposit no. {dep_number}"),
    };
    pdf.draw_text(
        MARGIN_X,
        pdf.cursor_y + 10.0,
        &number_line,
        10.5,
        true,
        (0.10, 0.12, 0.16),
    );
    pdf.cursor_y += 15.0;

    let count_line = match locale {
        PdfLocale::Fr => format!("Nb. chèques {}", detail.checks.len()),
        PdfLocale::En => format!("No. of checks: {}", detail.checks.len()),
    };
    pdf.draw_text(
        MARGIN_X,
        pdf.cursor_y + 10.0,
        &count_line,
        10.5,
        true,
        (0.10, 0.12, 0.16),
    );
    pdf.cursor_y += 20.0;

    // Checks table
    // Total content width = 515.28 pt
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
        let text_y = b.cursor_y + 14.5;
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
        b.cursor_y += h;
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
        let row_h = (max_lines as f64) * line_height + 8.0;

        pdf.ensure_space(row_h, &mut |b| draw_table_header(b));

        let base_y = pdf.cursor_y + 13.0;
        pdf.draw_text(
            col_x[0] + 5.0,
            base_y,
            &paid_at,
            font_size,
            false,
            (0.15, 0.18, 0.22),
        );
        for (i, line) in owner_lines.iter().enumerate() {
            pdf.draw_text(
                col_x[1] + 5.0,
                base_y + (i as f64) * line_height,
                line,
                font_size,
                false,
                (0.15, 0.18, 0.22),
            );
        }
        for (i, line) in bank_lines.iter().enumerate() {
            pdf.draw_text(
                col_x[2] + 5.0,
                base_y + (i as f64) * line_height,
                line,
                font_size,
                false,
                (0.15, 0.18, 0.22),
            );
        }
        for (i, line) in num_lines.iter().enumerate() {
            pdf.draw_text(
                col_x[3] + 5.0,
                base_y + (i as f64) * line_height,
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

        pdf.cursor_y += row_h;
        pdf.draw_line(
            MARGIN_X,
            pdf.cursor_y,
            MARGIN_X + CONTENT_WIDTH,
            pdf.cursor_y,
            0.4,
            (0.88, 0.90, 0.93),
        );
    }

    // Total line
    pdf.ensure_space(34.0, &mut |_| {});
    pdf.cursor_y += 22.0;
    let total_text = format!("Total {}", format_eur(dep.amount.map(|d| d.0)));
    pdf.draw_text_right(
        MARGIN_X + CONTENT_WIDTH,
        pdf.cursor_y,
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
        pdf.cursor_y + 12.0,
        title,
        16.0,
        true,
        (0.10, 0.12, 0.16),
    );
    pdf.cursor_y += 20.0;

    // Filter summary subtitle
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
        pdf.cursor_y + 9.0,
        &subtitle,
        8.5,
        false,
        (0.40, 0.44, 0.50),
    );
    pdf.cursor_y += 14.0;
    pdf.draw_line(
        MARGIN_X,
        pdf.cursor_y,
        PAGE_WIDTH - MARGIN_X,
        pdf.cursor_y,
        0.75,
        (0.82, 0.85, 0.89),
    );
    pdf.cursor_y += 12.0;

    // Columns: Treatment (255), Paid at (75), Type (105), Amount (80.28)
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
        let text_y = b.cursor_y + 14.5;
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
        b.cursor_y += h;
    };

    draw_table_header(&mut pdf);

    if listing.days.is_empty() {
        let empty_msg = match locale {
            PdfLocale::Fr => "Aucun enregistrement trouvé.",
            PdfLocale::En => "No records found.",
        };
        pdf.draw_text(
            MARGIN_X + 5.0,
            pdf.cursor_y + 20.0,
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
                .map(|s| s.chars().take(10).collect::<String>())
                .unwrap_or_default();
            let ptype = payment_type_label(item.payment_type, locale);
            let amount = format_eur(item.amount.map(|d| d.0));

            let label_lines = wrap_text(&label, col_widths[0] - 10.0, font_size, false);
            let row_h = (label_lines.len().max(1) as f64) * line_height + 7.0;

            pdf.ensure_space(row_h, &mut |b| draw_table_header(b));

            let base_y = pdf.cursor_y + 12.5;
            for (i, line) in label_lines.iter().enumerate() {
                pdf.draw_text(
                    col_x[0] + 5.0,
                    base_y + (i as f64) * line_height,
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

            pdf.cursor_y += row_h;
            pdf.draw_line(
                MARGIN_X,
                pdf.cursor_y,
                MARGIN_X + CONTENT_WIDTH,
                pdf.cursor_y,
                0.35,
                (0.90, 0.92, 0.94),
            );
        }

        // Day total row
        let day_prefix = match locale {
            PdfLocale::Fr => format!("Total du jour ({})", day.date),
            PdfLocale::En => format!("Day total ({})", day.date),
        };
        let day_summary =
            format_totals_summary(&day_prefix, day.total_amount, &day.totals_by_type, locale);
        let summary_lines = wrap_text(&day_summary, CONTENT_WIDTH - 12.0, 8.5, true);
        let summary_h = (summary_lines.len().max(1) as f64) * 11.5 + 8.0;

        pdf.ensure_space(summary_h, &mut |b| draw_table_header(b));
        pdf.fill_rect(
            MARGIN_X,
            pdf.cursor_y,
            CONTENT_WIDTH,
            summary_h,
            (0.955, 0.963, 0.975),
        );
        for (i, line) in summary_lines.iter().enumerate() {
            pdf.draw_text_right(
                MARGIN_X + CONTENT_WIDTH - 6.0,
                pdf.cursor_y + 13.0 + (i as f64) * 11.5,
                line,
                8.5,
                true,
                (0.15, 0.18, 0.22),
            );
        }
        pdf.cursor_y += summary_h;
        pdf.draw_line(
            MARGIN_X,
            pdf.cursor_y,
            MARGIN_X + CONTENT_WIDTH,
            pdf.cursor_y,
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
        let grand_h = (grand_lines.len().max(1) as f64) * 12.5 + 10.0;

        pdf.ensure_space(grand_h + 4.0, &mut |b| draw_table_header(b));
        pdf.cursor_y += 4.0;
        pdf.fill_rect(
            MARGIN_X,
            pdf.cursor_y,
            CONTENT_WIDTH,
            grand_h,
            (0.89, 0.91, 0.94),
        );
        for (i, line) in grand_lines.iter().enumerate() {
            pdf.draw_text_right(
                MARGIN_X + CONTENT_WIDTH - 6.0,
                pdf.cursor_y + 14.5 + (i as f64) * 12.5,
                line,
                9.5,
                true,
                (0.08, 0.10, 0.14),
            );
        }
        pdf.cursor_y += grand_h;
    }

    pdf.finish(title)
}

#[derive(Debug, Clone)]
pub struct TreatmentInvoiceData {
    pub office: Office,
    pub patient: PatientView,
    pub treatment: MedicalTreatmentView,
    pub payments: Vec<Payment>,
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
    for line in wrap_text(text, max_width, style.font_size, style.bold) {
        pdf.draw_text(x, y, &line, style.font_size, style.bold, style.rgb);
        y += style.line_height;
    }
    y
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

    pdf.draw_text(
        MARGIN_X,
        pdf.cursor_y + 14.0,
        title,
        18.0,
        true,
        (0.10, 0.12, 0.16),
    );

    let ref_label = match locale {
        PdfLocale::Fr => format!("N° {}", tr.id),
        PdfLocale::En => format!("No. {}", tr.id),
    };
    pdf.draw_text_right(
        MARGIN_X + CONTENT_WIDTH,
        pdf.cursor_y + 11.0,
        &ref_label,
        10.5,
        true,
        (0.15, 0.18, 0.22),
    );
    let date_formatted = format_slip_date(tr.date.as_deref(), locale);
    if !date_formatted.is_empty() {
        pdf.draw_text_right(
            MARGIN_X + CONTENT_WIDTH,
            pdf.cursor_y + 24.0,
            &date_formatted,
            9.5,
            false,
            (0.40, 0.44, 0.50),
        );
    }

    pdf.cursor_y += 30.0;
    pdf.draw_line(
        MARGIN_X,
        pdf.cursor_y,
        PAGE_WIDTH - MARGIN_X,
        pdf.cursor_y,
        0.75,
        (0.82, 0.85, 0.89),
    );
    pdf.cursor_y += 18.0;

    // Two-column header: Office (left) & Patient (right)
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

    let mut left_y = pdf.cursor_y + 10.0;
    if let Some(name) = off.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        left_y = draw_wrapped_block(&mut pdf, MARGIN_X, left_y, left_w, name, heading_style);
    }
    if let Some(addr) = off
        .address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        left_y = draw_wrapped_block(&mut pdf, MARGIN_X, left_y, left_w, addr, body_style);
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
        left_y = draw_wrapped_block(
            &mut pdf,
            MARGIN_X,
            left_y,
            left_w,
            &office_city_line,
            body_style,
        );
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
        left_y = draw_wrapped_block(&mut pdf, MARGIN_X, left_y, left_w, &phone_line, body_style);
    }
    if let Some(email) = off
        .email
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        left_y = draw_wrapped_block(&mut pdf, MARGIN_X, left_y, left_w, email, body_style);
    }
    if let Some(website) = off
        .website
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        left_y = draw_wrapped_block(&mut pdf, MARGIN_X, left_y, left_w, website, body_style);
    }

    let mut right_y = pdf.cursor_y + 10.0;
    let bill_to_label = match locale {
        PdfLocale::Fr => "Patient",
        PdfLocale::En => "Bill to",
    };
    pdf.draw_text(
        right_x,
        right_y,
        bill_to_label,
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
        right_y = draw_wrapped_block(
            &mut pdf,
            right_x,
            right_y,
            right_w,
            &patient_name,
            heading_style,
        );
    }
    if let Some(addr) = pat
        .address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        right_y = draw_wrapped_block(&mut pdf, right_x, right_y, right_w, addr, body_style);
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
            &mut pdf,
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
        right_y = draw_wrapped_block(&mut pdf, right_x, right_y, right_w, country, body_style);
    }
    if let Some(email) = pat
        .email
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        right_y = draw_wrapped_block(&mut pdf, right_x, right_y, right_w, email, muted_style);
    }

    pdf.cursor_y = left_y.max(right_y) + 18.0;

    // Treatment details table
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
    let header_y = pdf.cursor_y + 14.5;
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
    pdf.cursor_y += h;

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
    let base_y = pdf.cursor_y + 13.5;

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
    pdf.cursor_y += tr_row_h;
    pdf.draw_line(
        MARGIN_X,
        pdf.cursor_y,
        MARGIN_X + CONTENT_WIDTH,
        pdf.cursor_y,
        0.5,
        (0.84, 0.87, 0.90),
    );
    pdf.cursor_y += 14.0;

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
    pdf.draw_text(MARGIN_X, pdf.cursor_y, status_text, 9.5, true, status_rgb);
    pdf.cursor_y += 22.0;

    // Recorded payments section
    let payments_heading = match locale {
        PdfLocale::Fr => "Paiements enregistrés",
        PdfLocale::En => "Recorded payments",
    };
    pdf.ensure_space(40.0, &mut |_| {});
    pdf.draw_text(
        MARGIN_X,
        pdf.cursor_y,
        payments_heading,
        10.5,
        true,
        (0.10, 0.12, 0.16),
    );
    pdf.cursor_y += 10.0;

    if data.payments.is_empty() {
        let empty_msg = match locale {
            PdfLocale::Fr => "Aucun paiement enregistré.",
            PdfLocale::En => "No payments recorded.",
        };
        pdf.draw_text(
            MARGIN_X,
            pdf.cursor_y + 12.0,
            empty_msg,
            9.0,
            false,
            (0.45, 0.48, 0.52),
        );
        pdf.cursor_y += 24.0;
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
            let ty = b.cursor_y + 14.5;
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
            b.cursor_y += hdr_h;
        };

        draw_pay_header(&mut pdf);

        for pay in &data.payments {
            let row_h = 20.0;
            pdf.ensure_space(row_h, &mut |b| draw_pay_header(b));
            let row_y = pdf.cursor_y + 13.5;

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

            pdf.cursor_y += row_h;
            pdf.draw_line(
                MARGIN_X,
                pdf.cursor_y,
                MARGIN_X + CONTENT_WIDTH,
                pdf.cursor_y,
                0.35,
                (0.90, 0.92, 0.94),
            );
        }
        pdf.cursor_y += 16.0;
    }

    // Totals summary box (right-aligned)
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

    pdf.fill_rect(box_x, pdf.cursor_y, box_w, box_h, (0.955, 0.963, 0.975));
    pdf.draw_line(
        box_x,
        pdf.cursor_y,
        box_x + box_w,
        pdf.cursor_y,
        0.5,
        (0.84, 0.87, 0.90),
    );

    let (lbl_total, lbl_paid, lbl_balance) = match locale {
        PdfLocale::Fr => ("Total soin", "Total payé", "Reste à payer"),
        PdfLocale::En => ("Treatment total", "Total paid", "Balance due"),
    };

    let y1 = pdf.cursor_y + 17.0;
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

    pdf.cursor_y += box_h;

    pdf.finish(title)
}

pub fn write_temp_pdf(prefix: &str, bytes: &[u8]) -> Result<PathBuf, AppError> {
    let dir = std::env::temp_dir().join("medical-office");
    fs::create_dir_all(&dir)
        .map_err(|e| AppError::message(format!("Failed to create temp PDF directory: {e}")))?;

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let filename = format!("{prefix}-{nanos}-{seq}.pdf");
    let path = dir.join(filename);
    fs::write(&path, bytes)
        .map_err(|e| AppError::message(format!("Failed to write PDF file: {e}")))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::bank_deposits::{BankCheckDepositRow, BankDepositView};
    use crate::commands::payments::PaymentListingDayGroup;
    use crate::models::{Office, RailsDecimal};

    #[test]
    fn winansi_encodes_french_accents_and_euro() {
        let bytes = encode_winansi("Chèque n° 42 — 1 250,00 €");
        assert_eq!(bytes[2], 0xE8); // è
        assert!(bytes.contains(&0xB0)); // °
        assert!(bytes.contains(&0x97)); // —
        assert!(bytes.contains(&0x80)); // €
    }

    #[test]
    fn format_eur_matches_french_currency_style() {
        assert_eq!(format_eur(Some(0.0)), "0,00\u{00A0}€");
        assert_eq!(format_eur(Some(42.5)), "42,50\u{00A0}€");
        assert_eq!(format_eur(Some(1250.0)), "1\u{00A0}250,00\u{00A0}€");
        assert_eq!(format_eur(Some(-12.34)), "-12,34\u{00A0}€");
        assert_eq!(format_eur(None), "—");
    }

    #[test]
    fn format_slip_date_localizes_en_and_fr() {
        assert_eq!(
            format_slip_date(Some("2026-02-05 10:00:00"), PdfLocale::Fr),
            "05 févr. 2026"
        );
        assert_eq!(
            format_slip_date(Some("2026-02-05"), PdfLocale::En),
            "05 Feb 2026"
        );
        assert_eq!(format_slip_date(None, PdfLocale::Fr), "");
    }

    #[test]
    fn bank_deposit_pdf_generates_valid_multipage_document() {
        let checks: Vec<BankCheckDepositRow> = (1..=60)
            .map(|i| BankCheckDepositRow {
                id: i,
                account_owner: Some(format!("Patient Élodie #{i}")),
                bank_name: Some("Crédit Agricole".to_string()),
                check_number: Some(format!("CHK-{i:04}")),
                amount: Some(RailsDecimal(25.0)),
                status: Some(1),
                bank_deposit_id: Some(7),
                payment_id: Some(i),
                paid_at: Some("2026-04-02".to_string()),
                patient_first_name: Some("Élodie".to_string()),
                patient_last_name: Some("Dupont".to_string()),
            })
            .collect();

        let detail = BankDepositDetail {
            deposit: BankDepositView {
                id: 7,
                deposit_type: Some(1),
                number: Some(42),
                amount: Some(RailsDecimal(1500.0)),
                user_id: Some(1),
                deposit_date: Some("2026-04-02".to_string()),
                bank_account_id: Some(1),
                bank_account_name: Some("Banque Populaire".to_string()),
                bank_account_number: Some(123456789),
                checks_count: 60,
                created_at: None,
                updated_at: None,
            },
            office: Office {
                id: 1,
                name: Some("Cabinet Médical".to_string()),
                address: Some("10 Rue de la Paix".to_string()),
                city: Some("Lyon".to_string()),
                postal_code: Some("69001".to_string()),
                country_id: Some(73),
                phone: None,
                website: None,
                email: None,
                created_at: None,
                updated_at: None,
            },
            checks,
        };

        let bytes = build_bank_deposit_pdf(&detail, PdfLocale::Fr);
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("%PDF-1.4\n"));
        assert!(text.ends_with("%%EOF\n"));
        assert!(text.contains("/Type /Page"));
        // 60 checks must paginate beyond 1 page
        assert!(text.contains("/Count 2") || text.contains("/Count 3"));
        assert!(text.contains(&to_pdf_hex("Bordereau de remise en banque")));
        assert!(text.contains(&to_pdf_hex("Total 1\u{00A0}500,00\u{00A0}€")));
    }

    #[test]
    fn payment_listing_pdf_handles_empty_and_multipage() {
        let empty = PaymentListingResult {
            days: vec![],
            grand_total_amount: 0.0,
            grand_totals_by_type: vec![],
            filtered_total: 0,
            total: 0,
        };
        let empty_bytes =
            build_payment_listing_pdf(&empty, &PaymentListingFilter::default(), PdfLocale::En);
        let empty_text = String::from_utf8_lossy(&empty_bytes);
        assert!(empty_text.starts_with("%PDF-1.4\n"));
        assert!(empty_text.contains(&to_pdf_hex("No records found.")));

        let payments: Vec<PaymentView> = (1..=65)
            .map(|i| PaymentView {
                id: i,
                medical_treatment_id: Some(i),
                paid_at: Some("2026-04-02 00:00:00".to_string()),
                payment_type: Some(if i % 2 == 0 { 1 } else { 3 }),
                amount: Some(RailsDecimal(50.0)),
                user_id: Some(1),
                bank_deposit_id: None,
                created_at: None,
                updated_at: None,
                patient_id: Some(i),
                patient_first_name: Some("Jean".to_string()),
                patient_last_name: Some("Martin".to_string()),
                treatment_type_name: Some("Consultation ostéopathie".to_string()),
                treatment_date: Some("2026-04-02".to_string()),
                treatment_price: Some(RailsDecimal(50.0)),
                payment_bank_check: None,
            })
            .collect();

        let listing = PaymentListingResult {
            days: vec![PaymentListingDayGroup {
                date: "2026-04-02".to_string(),
                payments,
                total_amount: 3250.0,
                totals_by_type: vec![
                    PaymentTypeTotal {
                        payment_type: 1,
                        amount: 1600.0,
                    },
                    PaymentTypeTotal {
                        payment_type: 3,
                        amount: 1650.0,
                    },
                ],
            }],
            grand_total_amount: 3250.0,
            grand_totals_by_type: vec![
                PaymentTypeTotal {
                    payment_type: 1,
                    amount: 1600.0,
                },
                PaymentTypeTotal {
                    payment_type: 3,
                    amount: 1650.0,
                },
            ],
            filtered_total: 65,
            total: 65,
        };

        let bytes = build_payment_listing_pdf(
            &listing,
            &PaymentListingFilter {
                paid_at_gteq: Some("2026-04-01".to_string()),
                paid_at_lteq: Some("2026-04-30".to_string()),
                payment_type: None,
            },
            PdfLocale::Fr,
        );
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("%PDF-1.4\n"));
        assert!(text.ends_with("%%EOF\n"));
        assert!(!text.contains("/Count 1\n"));
        assert!(text.contains(&encode_hex_inner("Listing des paiements")));
        assert!(text.contains(&encode_hex_inner("3\u{00A0}250,00\u{00A0}€")));
    }

    #[test]
    fn treatment_invoice_pdf_renders_office_patient_treatment_payments_and_balance() {
        use crate::models::RailsBool;

        let data = TreatmentInvoiceData {
            office: Office {
                id: 1,
                name: Some("Cabinet Podologie Étoile".to_string()),
                address: Some("12 Avenue Victor Hugo".to_string()),
                city: Some("Lyon".to_string()),
                postal_code: Some("69002".to_string()),
                country_id: Some(75),
                phone: Some("04 72 00 11 22".to_string()),
                website: Some("https://cabinet-etoile.fr".to_string()),
                email: Some("contact@cabinet-etoile.fr".to_string()),
                created_at: None,
                updated_at: None,
            },
            patient: PatientView {
                id: 9,
                first_name: Some("Élodie".to_string()),
                last_name: Some("Dupont".to_string()),
                birthdate: None,
                profession: None,
                phone: None,
                mobile_phone: None,
                email: Some("elodie@example.fr".to_string()),
                address: Some("5 Rue de la République".to_string()),
                postal_code: Some("69001".to_string()),
                city: Some("Lyon".to_string()),
                country_id: Some(75),
                country_name: Some("France".to_string()),
                national_insurance_number: None,
                family_doctor_id: None,
                family_doctor_label: None,
                physical_therapists_id: None,
                physical_therapists_label: None,
                osteopath_id: None,
                osteopath_label: None,
                legal_guardian_id: None,
                note: None,
                diabetic: Some(RailsBool(false)),
                universal_healthcare_coverage: Some(RailsBool(false)),
                long_duration_disease: Some(RailsBool(false)),
                diabete_network_id: None,
                user_id: Some(1),
                created_at: None,
                updated_at: None,
                treatments_count: 1,
            },
            treatment: MedicalTreatmentView {
                id: 42,
                user_id: Some(1),
                patient_id: Some(9),
                patient_first_name: Some("Élodie".to_string()),
                patient_last_name: Some("Dupont".to_string()),
                patient_city: Some("Lyon".to_string()),
                date: Some("2026-03-10".to_string()),
                location_id: Some(1),
                medical_treatment_type_id: Some(3),
                treatment_type_name: Some("Semelles orthopédiques".to_string()),
                treatment_type_price: Some(RailsDecimal(140.0)),
                price: Some(RailsDecimal(140.0)),
                note: None,
                status: Some(0),
                payments_count: 1,
                payments_total: RailsDecimal(50.0),
                created_at: None,
                updated_at: None,
            },
            payments: vec![Payment {
                id: 7,
                medical_treatment_id: Some(42),
                paid_at: Some("2026-03-10 00:00:00".to_string()),
                payment_type: Some(1),
                amount: Some(RailsDecimal(50.0)),
                user_id: Some(1),
                bank_deposit_id: None,
                created_at: None,
                updated_at: None,
            }],
        };

        let fr_bytes = build_treatment_invoice_pdf(&data, PdfLocale::Fr);
        let fr_text = String::from_utf8_lossy(&fr_bytes);
        assert!(fr_text.starts_with("%PDF-1.4\n"));
        assert!(fr_text.ends_with("%%EOF\n"));
        assert!(fr_text.contains(&encode_hex_inner("Facture")));
        assert!(fr_text.contains(&encode_hex_inner("Cabinet Podologie Étoile")));
        assert!(fr_text.contains(&encode_hex_inner("12 Avenue Victor Hugo")));
        assert!(fr_text.contains(&encode_hex_inner("69002 Lyon")));
        assert!(fr_text.contains(&encode_hex_inner("Tél. : 04 72 00 11 22")));
        assert!(fr_text.contains(&encode_hex_inner("contact@cabinet-etoile.fr")));
        assert!(fr_text.contains(&encode_hex_inner("https://cabinet-etoile.fr")));
        assert!(fr_text.contains(&encode_hex_inner("Élodie Dupont")));
        assert!(fr_text.contains(&encode_hex_inner("5 Rue de la République")));
        assert!(fr_text.contains(&encode_hex_inner("69001 Lyon")));
        assert!(fr_text.contains(&encode_hex_inner("Semelles orthopédiques")));
        assert!(fr_text.contains(&encode_hex_inner("Cabinet")));
        assert!(fr_text.contains(&encode_hex_inner("Statut : Impayé")));
        assert!(fr_text.contains(&encode_hex_inner("Chèque")));
        assert!(fr_text.contains(&encode_hex_inner("140,00\u{00A0}€")));
        assert!(fr_text.contains(&encode_hex_inner("50,00\u{00A0}€")));
        assert!(fr_text.contains(&encode_hex_inner("90,00\u{00A0}€")));

        let mut paid_data = data;
        paid_data.treatment.status = Some(1);
        paid_data.treatment.location_id = Some(2);
        paid_data.payments = vec![];
        let en_bytes = build_treatment_invoice_pdf(&paid_data, PdfLocale::En);
        let en_text = String::from_utf8_lossy(&en_bytes);
        assert!(en_text.starts_with("%PDF-1.4\n"));
        assert!(en_text.contains(&encode_hex_inner("Invoice")));
        assert!(en_text.contains(&encode_hex_inner("Home")));
        assert!(en_text.contains(&encode_hex_inner("Status: Paid")));
        assert!(en_text.contains(&encode_hex_inner("No payments recorded.")));
    }
}
