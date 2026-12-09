use schemars::JsonSchema;

/// `pdf_info`.
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct PdfPathParams {
    /// Path to the PDF file.
    pub path: String,
}

/// `extract_pdf_text`.
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ExtractPdfTextParams {
    /// Path to the PDF file.
    pub path: String,
    /// 1-based page numbers to extract. Defaults to every page.
    #[serde(default)]
    pub pages: Option<Vec<u32>>,
    /// Maximum characters to return. Defaults to 100000, capped at 1000000.
    #[serde(default)]
    pub max_chars: Option<usize>,
}

/// `search_pdf_text`.
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct SearchPdfTextParams {
    /// Path to the PDF file.
    pub path: String,
    /// Text to search for in the document's text layer.
    pub query: String,
    /// Match case exactly. Defaults to false.
    #[serde(default)]
    pub case_sensitive: Option<bool>,
    /// Maximum matches to return. Defaults to 50, capped at 500.
    #[serde(default)]
    pub max_results: Option<usize>,
    /// Characters of context shown around each match. Defaults to 80, capped at 500.
    #[serde(default)]
    pub context_chars: Option<usize>,
}
