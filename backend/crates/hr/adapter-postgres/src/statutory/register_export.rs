use super::register::{RegisterDownload, RegisterQuery};
use crate::file_passkey::FilePasskey;
use crate::{HrError, HrService};
use console_hr_domain::import::grid::column_letter;
use console_hr_domain::register::only_label;
use console_platform_authz::Principal;
use console_platform_excel::umya_spreadsheet;
use serde::Deserialize;

const XLSX_FILE: &str = "worker-register.xlsx";
const PRINT_FILE: &str = "worker-register.json";

#[derive(Default, Deserialize)]
pub struct RegisterExport {
    pub format: String,
    pub export_purpose: Option<String>,
    #[serde(skip)]
    pub passkey: FilePasskey,
}

#[derive(Debug)]
pub struct RegisterFile {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
    pub filename: &'static str,
}

impl HrService {
    pub async fn export_worker_register(
        &self,
        principal: Principal,
        query: RegisterQuery,
        export: RegisterExport,
    ) -> Result<RegisterFile, HrError> {
        let filename = match export.format.as_str() {
            "xlsx" => XLSX_FILE,
            "pdf" => PRINT_FILE,
            _ => return Err(HrError::validation("format must be xlsx or pdf")),
        };
        let download = RegisterDownload {
            purpose: export.export_purpose.unwrap_or_default(),
            format: export.format,
            filename,
            passkey: export.passkey,
        };
        let page = self.register_read(principal, query, Some(download)).await?;
        if filename == PRINT_FILE {
            return Ok(RegisterFile {
                bytes: serde_json::to_vec(&page)
                    .map_err(|_| HrError::internal("register print data could not be written"))?,
                content_type: "application/json",
                filename,
            });
        }
        let mut book = umya_spreadsheet::new_file();
        let sheet = book
            .sheet_mut(0)
            .map_err(|_| HrError::internal("workbook has no sheet"))?;
        sheet.set_name(page.as_of.as_str());
        let mut title = format!("{} · {}", page.workplace_name, page.as_of);
        if !page.departments.is_empty() {
            title = format!("{title} · {}", only_label(&page.departments));
        }
        sheet.cell_mut((1u32, 1u32)).set_value_string(title);
        let mut widths = vec![0; page.headers.len()];
        for (n, row) in std::iter::once(&page.headers)
            .chain(page.items.iter().map(|r| &r.cells))
            .enumerate()
        {
            let y = u32::try_from(n)
                .map_err(|_| HrError::internal("register exceeds workbook row limit"))?
                + 2;
            for (x, value) in row.iter().enumerate() {
                // A Korean letter takes two of the column's digits; longer text wraps.
                let wide = value.chars().map(|c| 1 + u32::from(!c.is_ascii())).sum();
                widths[x] = u32::max(widths[x], wide);
                let x = u32::try_from(x)
                    .map_err(|_| HrError::internal("register exceeds workbook column limit"))?
                    + 1;
                // Typed string cells: employee text is never treated as a spreadsheet formula.
                sheet.cell_mut((x, y)).set_value_string(value);
                sheet.style_mut((x, y)).alignment_mut().set_wrap_text(true);
            }
        }
        for (x, wide) in (0..).zip(widths) {
            sheet
                .column_dimension_mut(&column_letter(x))
                .set_width(f64::from(wide.min(40) + 2));
        }
        let mut bytes = Vec::new();
        umya_spreadsheet::writer::xlsx::write_writer(&book, &mut bytes)
            .map_err(|_| HrError::internal("register workbook could not be written"))?;
        Ok(RegisterFile {
            bytes,
            content_type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            filename,
        })
    }
}
