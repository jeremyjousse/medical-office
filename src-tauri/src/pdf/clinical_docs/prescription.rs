use super::super::builder::{PdfBuilder, PdfLocale, CONTENT_WIDTH, MARGIN_X, PAGE_WIDTH};
use super::{
    draw_document_top_header, draw_office_and_patient_header, draw_signature_block,
    draw_wrapped_block, format_place_and_date, PrescriptionPdfData, WrappedTextStyle,
};

const RX_HEADING_STYLE: WrappedTextStyle = WrappedTextStyle {
    font_size: 11.5,
    bold: true,
    rgb: (0.10, 0.12, 0.16),
    line_height: 17.0,
};

const RX_BODY_STYLE: WrappedTextStyle = WrappedTextStyle {
    font_size: 11.0,
    bold: false,
    rgb: (0.15, 0.18, 0.22),
    line_height: 16.5,
};

const RX_NOTE_STYLE: WrappedTextStyle = WrappedTextStyle {
    font_size: 9.8,
    bold: false,
    rgb: (0.25, 0.28, 0.34),
    line_height: 14.0,
};

fn draw_pod_gradation_body(
    pdf: &mut PdfBuilder,
    grade: i64,
    care_location: &str,
    sessions: i64,
    locale: PdfLocale,
) {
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
                "Prescription for the treatment of a recognized long-term condition".to_string(),
                "Following initial podological diagnosis and assessment:".to_string(),
                format!("Diabetic patient at podological risk grade: {grade}"),
                format!("Preventive care prescription at {loc_en}"),
                format!("Number of annual sessions: {sessions}"),
            )
        }
    };

    let mut y = pdf.y();
    y = draw_wrapped_block(pdf, MARGIN_X, y, CONTENT_WIDTH, &l1, RX_HEADING_STYLE);
    y += 6.0;
    y = draw_wrapped_block(pdf, MARGIN_X, y, CONTENT_WIDTH, &l2, RX_BODY_STYLE);
    y += 4.0;
    y = draw_wrapped_block(pdf, MARGIN_X, y, CONTENT_WIDTH, &l3, RX_HEADING_STYLE);
    y += 4.0;
    y = draw_wrapped_block(pdf, MARGIN_X, y, CONTENT_WIDTH, &l4, RX_BODY_STYLE);
    y += 4.0;
    y = draw_wrapped_block(pdf, MARGIN_X, y, CONTENT_WIDTH, &l5, RX_HEADING_STYLE);
    pdf.advance_to_at_least(y + 14.0);
}

#[must_use]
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

    if rx.prescription_type == "pod_gradation" {
        let grade = rx.pod_grade.or(pat.pod_grade).unwrap_or(1);
        let care_location = rx
            .care_location
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("DOMICILE");
        let sessions = rx.annual_sessions.unwrap_or(5);
        draw_pod_gradation_body(&mut pdf, grade, care_location, sessions, locale);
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
            RX_HEADING_STYLE,
        );
        pdf.advance_to_at_least(next_y + 14.0);
    }

    if let Some(note) = rx.note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let note_label = match locale {
            PdfLocale::Fr => "Note :",
            PdfLocale::En => "Note:",
        };
        pdf.draw_text(MARGIN_X, pdf.y(), note_label, 9.8, true, (0.20, 0.23, 0.28));
        pdf.advance_y(14.0);
        let start_y = pdf.y();
        let next_y = draw_wrapped_block(
            &mut pdf,
            MARGIN_X,
            start_y,
            CONTENT_WIDTH,
            note,
            RX_NOTE_STYLE,
        );
        pdf.advance_to_at_least(next_y + 16.0);
    }

    pdf.advance_y(18.0);
    draw_signature_block(&mut pdf, off, data.signature.as_ref(), locale);

    pdf.finish(title)
}
