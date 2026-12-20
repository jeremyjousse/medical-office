use crate::error::AppError;
use crate::models::parse_rails_date;
use chrono::Datelike;
use image::{DynamicImage, ImageFormat, ImageReader, RgbImage};
use std::fmt::Write as _;
use std::fs;
use std::io::{Cursor, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) const PAGE_WIDTH: f64 = 595.28; // A4 width in pt
pub(super) const PAGE_HEIGHT: f64 = 841.89; // A4 height in pt
pub(super) const MARGIN_X: f64 = 40.0;
pub(super) const MARGIN_TOP: f64 = 42.0;
pub(super) const MARGIN_BOTTOM: f64 = 44.0;
pub(super) const CONTENT_WIDTH: f64 = PAGE_WIDTH - 2.0 * MARGIN_X;
pub(super) const MAX_CONTENT_Y: f64 = PAGE_HEIGHT - MARGIN_BOTTOM;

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

pub(super) fn encode_hex_inner(s: &str) -> String {
    let bytes = encode_winansi(s);
    let mut hex = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(hex, "{b:02X}");
    }
    hex
}

pub(super) fn to_pdf_hex(s: &str) -> String {
    format!("<{}>", encode_hex_inner(s))
}

fn winansi_glyph_width(byte: u8, bold: bool) -> u16 {
    let ascii = match byte {
        0x80 => b'E',
        0x85 => b'M',
        0x8A => b'S',
        0x8C => b'W',
        0x8E => b'Z',
        0x91 | 0x92 => b'\'',
        0x93 | 0x94 => b'"',
        0x95 => b'o',
        0x96 => b'n',
        0x97 => return 1000,
        0x9A => b's',
        0x9C => b'w',
        0x9E => b'z',
        0x9F => b'Y',
        0xA0 => b' ',
        0xAB | 0xBB => b'o',
        0xB0 => b' ',
        0xB7 => b'.',
        0xC0..=0xC5 => b'A',
        0xC6 => b'W',
        0xC7 => b'C',
        0xC8..=0xCB => b'E',
        0xCC..=0xCF => b'I',
        0xD0 => b'D',
        0xD1 => b'N',
        0xD2..=0xD6 | 0xD8 => b'O',
        0xD9..=0xDC => b'U',
        0xDD => b'Y',
        0xDF => b's',
        0xE0..=0xE5 => b'a',
        0xE6 => b'w',
        0xE7 => b'c',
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
            b'&' | b'A' | b'B' | b'C' | b'D' | b'H' | b'K' | b'N' | b'P' | b'R' | b'U' | b'V'
            | b'X' | b'Y' => 722,
            b'G' | b'O' | b'Q' | b'w' => 778,
            b'%' | b'M' | b'm' => 889,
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

pub(super) fn wrap_text(text: &str, max_width: f64, font_size: f64, bold: bool) -> Vec<String> {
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

#[derive(Debug, Clone)]
pub struct PdfSignatureImage {
    pub width: u32,
    pub height: u32,
    pub jpeg_bytes: Vec<u8>,
}

pub fn prepare_signature_image_from_dynamic(
    img: DynamicImage,
) -> Result<PdfSignatureImage, AppError> {
    let resized = img.thumbnail(600, 240);
    let rgba = resized.to_rgba8();
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return Err(AppError::message("Signature image has zero dimensions."));
    }

    // Composite alpha channel onto white so transparent PNG signatures render cleanly on A4 paper.
    let mut rgb = RgbImage::new(width, height);
    for (x, y, px) in rgba.enumerate_pixels() {
        let [r, g, b, a] = px.0;
        let alpha = u16::from(a);
        let inv = 255 - alpha;
        let out_r = ((u16::from(r) * alpha + 255 * inv) / 255) as u8;
        let out_g = ((u16::from(g) * alpha + 255 * inv) / 255) as u8;
        let out_b = ((u16::from(b) * alpha + 255 * inv) / 255) as u8;
        rgb.put_pixel(x, y, image::Rgb([out_r, out_g, out_b]));
    }

    let mut jpeg_bytes = Vec::new();
    DynamicImage::ImageRgb8(rgb)
        .write_to(&mut Cursor::new(&mut jpeg_bytes), ImageFormat::Jpeg)
        .map_err(|e| AppError::message(format!("Failed to encode signature image: {e}")))?;

    Ok(PdfSignatureImage {
        width,
        height,
        jpeg_bytes,
    })
}

pub fn load_signature_image_from_path(path: &Path) -> Result<PdfSignatureImage, AppError> {
    let img = ImageReader::open(path)
        .map_err(|e| AppError::message(format!("Failed to read signature image: {e}")))?
        .with_guessed_format()
        .map_err(|e| AppError::message(format!("Failed to detect signature image format: {e}")))?
        .decode()
        .map_err(|e| AppError::message(format!("Invalid signature image: {e}")))?;
    prepare_signature_image_from_dynamic(img)
}

pub(super) struct PdfBuilder {
    pages: Vec<String>,
    images: Vec<PdfSignatureImage>,
    current_page: usize,
    cursor_y: f64,
}

impl PdfBuilder {
    pub(super) fn new() -> Self {
        Self {
            pages: vec![String::new()],
            images: Vec::new(),
            current_page: 0,
            cursor_y: MARGIN_TOP,
        }
    }

    pub(super) fn y(&self) -> f64 {
        self.cursor_y
    }

    pub(super) fn advance_y(&mut self, dy: f64) {
        self.cursor_y += dy;
    }

    pub(super) fn advance_to_at_least(&mut self, min_y: f64) {
        if min_y > self.cursor_y {
            self.cursor_y = min_y;
        }
    }

    pub(super) fn add_image(&mut self, img: PdfSignatureImage) -> usize {
        self.images.push(img);
        self.images.len() - 1
    }

    pub(super) fn draw_image(
        &mut self,
        image_idx: usize,
        x: f64,
        top_y: f64,
        max_w: f64,
        max_h: f64,
    ) -> f64 {
        let Some(img) = self.images.get(image_idx) else {
            return 0.0;
        };
        let iw = f64::from(img.width.max(1));
        let ih = f64::from(img.height.max(1));
        let scale = (max_w / iw).min(max_h / ih).min(1.0);
        let draw_w = iw * scale;
        let draw_h = ih * scale;
        let bottom_y = PAGE_HEIGHT - top_y - draw_h;
        let im_num = image_idx + 1;
        let _ = writeln!(
            self.stream(),
            "q {draw_w:.2} 0 0 {draw_h:.2} {x:.2} {bottom_y:.2} cm /Im{im_num} Do Q"
        );
        draw_h
    }

    fn new_page(&mut self) {
        self.pages.push(String::new());
        self.current_page = self.pages.len() - 1;
        self.cursor_y = MARGIN_TOP;
    }

    pub(super) fn ensure_space<F>(&mut self, needed_height: f64, on_new_page: &mut F)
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

    pub(super) fn draw_text(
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

    pub(super) fn draw_text_right(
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

    pub(super) fn draw_line(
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

    pub(super) fn fill_rect(&mut self, x: f64, top_y: f64, w: f64, h: f64, rgb: (f64, f64, f64)) {
        let bottom_y = PAGE_HEIGHT - top_y - h;
        let _ = writeln!(
            self.stream(),
            "q {:.3} {:.3} {:.3} rg {x:.2} {bottom_y:.2} {w:.2} {h:.2} re f Q",
            rgb.0,
            rgb.1,
            rgb.2
        );
    }

    pub(super) fn draw_table_header_band(&mut self, height: f64) {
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

    pub(super) fn finish(mut self, title: &str) -> Vec<u8> {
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

        let mut out = Vec::new();
        out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

        let mut offsets: Vec<usize> = vec![0];
        let first_image_obj = 6usize;
        let first_page_obj = first_image_obj + self.images.len();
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

        for (idx, img) in self.images.iter().enumerate() {
            let obj_id = first_image_obj + idx;
            let mut img_obj = Vec::with_capacity(img.jpeg_bytes.len() + 192);
            let _ = write!(
                &mut img_obj,
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
                img.width,
                img.height,
                img.jpeg_bytes.len()
            );
            img_obj.extend_from_slice(&img.jpeg_bytes);
            img_obj.extend_from_slice(b"\nendstream");
            push_pdf_obj(&mut out, &mut offsets, obj_id, &img_obj);
        }

        let xobject_dict = if self.images.is_empty() {
            String::new()
        } else {
            let entries: Vec<String> = (0..self.images.len())
                .map(|idx| format!("/Im{} {} 0 R", idx + 1, first_image_obj + idx))
                .collect();
            format!(" /XObject << {} >>", entries.join(" "))
        };

        for (i, content) in self.pages.iter().enumerate() {
            let page_obj = first_page_obj + i * 2;
            let content_obj = page_obj + 1;
            let page_dict = format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_WIDTH:.2} {PAGE_HEIGHT:.2}] \
                 /Resources << /Font << /F1 3 0 R /F2 4 0 R >>{xobject_dict} >> /Contents {content_obj} 0 R >>"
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
