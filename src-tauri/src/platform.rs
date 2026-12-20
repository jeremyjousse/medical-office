use crate::error::{is_valid_email, AppError};
use crate::models::{Office, PatientView};
use crate::pdf::{write_temp_pdf, PdfLocale};
use std::path::Path;

pub(crate) async fn open_path_in_viewer_async(path: std::path::PathBuf) -> Result<(), AppError> {
    tauri::async_runtime::spawn_blocking(move || open_path_in_macos_viewer(&path))
        .await
        .map_err(|e| AppError::message(format!("Failed to launch viewer task: {e}")))?
}

pub(crate) async fn open_temp_pdf_in_viewer(
    prefix: String,
    bytes: Vec<u8>,
) -> Result<(), AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = write_temp_pdf(&prefix, &bytes)?;
        open_path_in_macos_viewer(&path)
    })
    .await
    .map_err(|e| AppError::message(format!("Failed to open PDF in viewer: {e}")))?
}

pub(crate) async fn send_pdf_mail_draft(
    pdf_prefix: String,
    recipient_email: String,
    subject: String,
    body: String,
    pdf_bytes: Vec<u8>,
) -> Result<(), AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = write_temp_pdf(&pdf_prefix, &pdf_bytes)?;
        open_apple_mail_draft(&recipient_email, &subject, &body, &path)
    })
    .await
    .map_err(|e| AppError::message(format!("Failed to launch Apple Mail task: {e}")))?
}

pub(crate) fn build_patient_mail_envelope<F>(
    patient: &PatientView,
    office: &Office,
    locale: PdfLocale,
    missing_email_message: &str,
    build_intro: F,
) -> Result<(String, String), AppError>
where
    F: FnOnce(&str) -> String,
{
    let recipient_email = patient.email.as_deref().map_or("", str::trim).to_string();
    if recipient_email.is_empty() || !is_valid_email(&recipient_email) {
        return Err(AppError::blocked(
            "patient_email_required",
            missing_email_message,
        ));
    }

    let patient_name = [
        patient.first_name.as_deref().unwrap_or("").trim(),
        patient.last_name.as_deref().unwrap_or("").trim(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ");

    let greeting = match (locale, patient_name.is_empty()) {
        (PdfLocale::Fr, true) => "Bonjour,".to_string(),
        (PdfLocale::Fr, false) => format!("Bonjour {patient_name},"),
        (PdfLocale::En, true) => "Hello,".to_string(),
        (PdfLocale::En, false) => format!("Hello {patient_name},"),
    };

    let intro = build_intro(&patient_name);

    let office_name = office.name.as_deref().map_or("", str::trim);
    let closing = match (locale, office_name.is_empty()) {
        (PdfLocale::Fr, true) => "Cordialement,".to_string(),
        (PdfLocale::Fr, false) => format!("Cordialement,\n{office_name}"),
        (PdfLocale::En, true) => "Best regards,".to_string(),
        (PdfLocale::En, false) => format!("Best regards,\n{office_name}"),
    };

    Ok((
        recipient_email,
        format!("{greeting}\n\n{intro}\n\n{closing}"),
    ))
}

#[cfg(target_os = "macos")]
fn open_path_in_macos_viewer(path: &Path) -> Result<(), AppError> {
    let status = std::process::Command::new("open")
        .arg(path)
        .status()
        .map_err(|e| AppError::message(format!("Failed to launch macOS viewer: {e}")))?;
    if !status.success() {
        return Err(AppError::message(format!(
            "macOS viewer exited with status {status}."
        )));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn open_path_in_macos_viewer(_path: &Path) -> Result<(), AppError> {
    Err(AppError::message(
        "Opening in the default viewer is only supported on macOS.",
    ))
}

#[cfg(target_os = "macos")]
fn open_apple_mail_draft(
    recipient: &str,
    subject: &str,
    body: &str,
    attachment_path: &Path,
) -> Result<(), AppError> {
    const MAIL_DRAFT_SCRIPT: &str = r#"on run argv
    set recipientEmail to item 1 of argv
    set mailSubject to item 2 of argv
    set mailBody to item 3 of argv
    set attachmentPath to item 4 of argv
    set attachmentFile to POSIX file attachmentPath as alias

    tell application "Mail"
        activate
        set newMessage to make new outgoing message with properties {subject:mailSubject, content:mailBody & linefeed & linefeed, visible:true}
        tell newMessage
            make new to recipient at end of to recipients with properties {address:recipientEmail}
            make new attachment with properties {file name:attachmentFile} at after the last paragraph
        end tell
    end tell
end run"#;

    let path_str = attachment_path
        .to_str()
        .ok_or_else(|| AppError::message("Temporary PDF path is not valid UTF-8."))?;

    let output = std::process::Command::new("osascript")
        .arg("-e")
        .arg(MAIL_DRAFT_SCRIPT)
        .args([recipient, subject, body, path_str])
        .output()
        .map_err(|e| AppError::message(format!("Failed to launch Apple Mail: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let detail = if stderr.is_empty() {
            format!("osascript exited with status {}", output.status)
        } else {
            stderr
        };
        return Err(AppError::message(format!(
            "Failed to prepare email draft in Apple Mail: {detail}"
        )));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn open_apple_mail_draft(
    _recipient: &str,
    _subject: &str,
    _body: &str,
    _attachment_path: &Path,
) -> Result<(), AppError> {
    Err(AppError::message(
        "Apple Mail integration is only supported on macOS.",
    ))
}
