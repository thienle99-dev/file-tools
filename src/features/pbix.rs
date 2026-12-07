//! In-memory PBIX package sessions. PBIX is treated as a ZIP container; the
//! embedded Analysis Services model remains opaque and is never rewritten.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;

const MAX_ENTRIES: usize = 10_000;
const PATCHABLE: &[&str] = &["Report", "Metadata", "DiagramLayout"];

pub(crate) mod tools;

pub fn registrations() -> Vec<crate::server::ToolRegistration> {
    crate::server::registrations_for(
        tools::router()
            .list_all()
            .into_iter()
            .map(|tool| tool.name.to_string()),
        "pbix",
    )
}

#[derive(Debug, Clone)]
struct Component {
    bytes: Arc<Vec<u8>>,
    directory: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LoadPbixParams {
    pub path: String,
}
#[derive(Debug, Deserialize, JsonSchema)]
pub struct PbixSessionParams {
    pub session_id: String,
}
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExtractPbixParams {
    pub session_id: String,
    pub destination: String,
}
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReadPbixComponentParams {
    pub session_id: String,
    pub component: String,
}
#[derive(Debug, Deserialize, JsonSchema)]
pub struct PatchPbixComponentParams {
    pub session_id: String,
    pub component: String,
    pub content: String,
}
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SavePbixParams {
    pub session_id: String,
    pub output_path: String,
}

#[derive(Debug)]
struct Package {
    source_path: PathBuf,
    components: BTreeMap<String, Component>,
    original_bytes: u64,
    dirty: bool,
}

#[derive(Debug, Default)]
pub struct PbixManager {
    sessions: Mutex<HashMap<String, Package>>,
    max_sessions: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct PbixInfo {
    pub session_id: String,
    pub source_path: String,
    pub package_bytes: u64,
    pub component_count: usize,
    pub components: Vec<String>,
    pub dirty: bool,
    pub capabilities: Vec<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ValidationReport {
    pub valid_zip: bool,
    pub valid_package: bool,
    pub pbix_markers: Vec<String>,
    pub missing_markers: Vec<String>,
    pub component_count: usize,
    pub total_uncompressed_bytes: u64,
    pub errors: Vec<String>,
}

impl PbixManager {
    pub fn new(max_sessions: usize) -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            max_sessions,
        }
    }

    pub fn load(&self, path: &Path, max_bytes: u64) -> Result<PbixInfo, String> {
        let meta = std::fs::symlink_metadata(path).map_err(|e| format!("io_error: {e}"))?;
        if !meta.file_type().is_file() {
            return Err("not_a_regular_file: expected a regular PBIX file".into());
        }
        if meta.len() > max_bytes {
            return Err(format!("file_too_large: exceeds {max_bytes} bytes"));
        }
        let file = std::fs::File::open(path).map_err(|e| format!("io_error: {e}"))?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("invalid_pbix: {e}"))?;
        if archive.len() > MAX_ENTRIES {
            return Err(format!("package_too_many_entries: exceeds {MAX_ENTRIES}"));
        }
        let mut components = BTreeMap::new();
        let mut total = 0u64;
        for index in 0..archive.len() {
            let mut entry = archive
                .by_index(index)
                .map_err(|e| format!("invalid_pbix: {e}"))?;
            let name = entry
                .enclosed_name()
                .ok_or_else(|| "unsafe_package_path: entry escapes package root".to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            if entry.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
                return Err("unsupported_package_entry: symlinks are not supported".into());
            }
            total = total
                .checked_add(entry.size())
                .ok_or_else(|| "package_too_large: size overflow".to_string())?;
            if total > max_bytes {
                return Err(format!(
                    "package_too_large: uncompressed contents exceed {max_bytes} bytes"
                ));
            }
            let cap = usize::try_from(entry.size())
                .map_err(|_| "package_too_large: component cannot fit memory".to_string())?;
            let mut bytes = Vec::with_capacity(cap);
            entry
                .read_to_end(&mut bytes)
                .map_err(|e| format!("component_read_error: {e}"))?;
            if bytes.len() as u64 != entry.size() {
                return Err("invalid_package: component size mismatch".into());
            }
            if components
                .insert(
                    name,
                    Component {
                        bytes: Arc::new(bytes),
                        directory: entry.is_dir(),
                    },
                )
                .is_some()
            {
                return Err("duplicate_package_path: entries collide".into());
            }
        }
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| "session_lock_error: PBIX session registry poisoned".to_string())?;
        if sessions.len() >= self.max_sessions {
            return Err(format!(
                "session_limit_reached: maximum {} PBIX sessions",
                self.max_sessions
            ));
        }
        let id = uuid::Uuid::new_v4().to_string();
        let pkg = Package {
            source_path: path.to_path_buf(),
            components,
            original_bytes: meta.len(),
            dirty: false,
        };
        let info = info(&id, &pkg);
        sessions.insert(id, pkg);
        Ok(info)
    }

    pub fn info(&self, id: &str) -> Result<PbixInfo, String> {
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| "session_lock_error: PBIX session registry poisoned".to_string())?;
        sessions
            .get(id)
            .map(|p| info(id, p))
            .ok_or_else(|| "session_not_found: unknown PBIX session_id".into())
    }

    pub fn components(&self, id: &str) -> Result<Vec<String>, String> {
        Ok(self.package(id)?.components.keys().cloned().collect())
    }

    /// Read any package entry as raw bytes, bounded by `max_bytes`.
    pub fn read_component_bytes(
        &self,
        id: &str,
        component: &str,
        max_bytes: u64,
    ) -> Result<Vec<u8>, String> {
        let p = self.package(id)?;
        let c = p
            .components
            .get(component)
            .ok_or_else(|| "component_not_found: unknown package component".to_string())?;
        if c.directory {
            return Err("invalid_component: expected a file component".into());
        }
        if c.bytes.len() as u64 > max_bytes {
            return Err(format!("component_too_large: exceeds {max_bytes} bytes"));
        }
        Ok(c.bytes.as_ref().clone())
    }

    /// Atomically read-modify-write an existing file component. The closure
    /// receives the current bytes and returns replacement bytes plus a result.
    /// The session lock is held across the whole operation so concurrent edits
    /// cannot interleave.
    pub fn update_component<T>(
        &self,
        id: &str,
        component: &str,
        max_bytes: u64,
        update: impl FnOnce(&[u8]) -> Result<(Vec<u8>, T), String>,
    ) -> Result<T, String> {
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| "session_lock_error: PBIX session registry poisoned".to_string())?;
        let p = sessions
            .get_mut(id)
            .ok_or_else(|| "session_not_found: unknown PBIX session_id".to_string())?;
        let c = p
            .components
            .get_mut(component)
            .ok_or_else(|| "component_not_found: unknown package component".to_string())?;
        if c.directory {
            return Err("invalid_component: expected a file component".into());
        }
        if c.bytes.len() as u64 > max_bytes {
            return Err(format!("component_too_large: exceeds {max_bytes} bytes"));
        }
        let (bytes, result) = update(c.bytes.as_slice())?;
        if bytes.len() as u64 > max_bytes {
            return Err(format!("component_too_large: exceeds {max_bytes} bytes"));
        }
        c.bytes = Arc::new(bytes);
        p.dirty = true;
        Ok(result)
    }

    pub fn read(
        &self,
        id: &str,
        component: &str,
        max_bytes: u64,
    ) -> Result<serde_json::Value, String> {
        let p = self.package(id)?;
        let c = p
            .components
            .get(component)
            .ok_or_else(|| "component_not_found: unknown package component".to_string())?;
        if c.directory {
            return Err("invalid_component: expected a file component".into());
        }
        if c.bytes.len() as u64 > max_bytes {
            return Err(format!("component_too_large: exceeds {max_bytes} bytes"));
        }
        Ok(match String::from_utf8(c.bytes.as_ref().clone()) {
            Ok(content) => {
                serde_json::json!({"encoding":"utf-8","content":content,"size_bytes":c.bytes.len()})
            }
            Err(_) => {
                serde_json::json!({"encoding":"base64","content":base64_encode(&c.bytes),"size_bytes":c.bytes.len()})
            }
        })
    }

    pub fn patch(
        &self,
        id: &str,
        component: &str,
        content: &str,
        max_bytes: u64,
    ) -> Result<PbixInfo, String> {
        if !PATCHABLE.contains(&component) {
            return Err(format!(
                "unsupported_component: only {} can be patched",
                PATCHABLE.join(", ")
            ));
        }
        if content.len() as u64 > max_bytes {
            return Err(format!("component_too_large: exceeds {max_bytes} bytes"));
        }
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| "session_lock_error: PBIX session registry poisoned".to_string())?;
        let p = sessions
            .get_mut(id)
            .ok_or_else(|| "session_not_found: unknown PBIX session_id".to_string())?;
        let c = p
            .components
            .get_mut(component)
            .ok_or_else(|| "component_not_found: component must already exist".to_string())?;
        if c.directory {
            return Err("invalid_component: expected a file component".into());
        }
        c.bytes = Arc::new(content.as_bytes().to_vec());
        p.dirty = true;
        Ok(info(id, p))
    }

    pub fn validate(&self, id: &str) -> Result<ValidationReport, String> {
        let p = self.package(id)?;
        Ok(validate_components(&p.components))
    }

    pub fn extract(&self, id: &str, destination: &Path) -> Result<usize, String> {
        let p = self.package(id)?;
        if destination.exists() && !destination.is_dir() {
            return Err("invalid_destination: expected a directory".into());
        }
        std::fs::create_dir_all(destination).map_err(|e| format!("io_error: {e}"))?;
        let root = std::fs::canonicalize(destination).map_err(|e| format!("io_error: {e}"))?;
        let mut count = 0;
        for (name, c) in &p.components {
            let target = root.join(name);
            if !target.starts_with(&root) {
                return Err("unsafe_package_path: entry escapes destination".into());
            }
            if c.directory {
                std::fs::create_dir_all(&target).map_err(|e| format!("io_error: {e}"))?;
                continue;
            }
            let parent = target
                .parent()
                .ok_or_else(|| "invalid_destination: missing parent".to_string())?;
            std::fs::create_dir_all(parent).map_err(|e| format!("io_error: {e}"))?;
            let canonical_parent =
                std::fs::canonicalize(parent).map_err(|e| format!("io_error: {e}"))?;
            if !canonical_parent.starts_with(&root) {
                return Err("unsafe_destination: parent resolves outside destination".into());
            }
            let mut output = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
                .map_err(|e| {
                    if e.kind() == std::io::ErrorKind::AlreadyExists {
                        "destination_exists: refusing to overwrite extracted component".to_string()
                    } else {
                        format!("io_error: {e}")
                    }
                })?;
            std::io::Write::write_all(&mut output, c.bytes.as_slice())
                .map_err(|e| format!("io_error: {e}"))?;
            count += 1;
        }
        Ok(count)
    }

    pub fn save(
        &self,
        id: &str,
        output: &Path,
        coordinator: &crate::shared::file_io::write_coordinator::WriteCoordinator,
    ) -> Result<u64, String> {
        use crate::shared::file_io::write_coordinator::OwnerId;
        use std::io::Write;
        let p = self.package(id)?;
        if output.exists() {
            return Err("destination_exists: choose a new output path".into());
        }
        if output == p.source_path
            || std::fs::canonicalize(output).ok().as_ref()
                == std::fs::canonicalize(&p.source_path).ok().as_ref()
        {
            return Err("source_overwrite_denied: choose a new PBIX path".into());
        }
        let entries = p.components;
        let owner = OwnerId(format!("pbix-save:{}", uuid::Uuid::new_v4()));
        let mut total = 0u64;
        coordinator
            .write(output, &owner, true, |file| {
                let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
                let options = SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated);
                for (name, component) in entries {
                    if component.directory {
                        writer
                            .add_directory(name, options)
                            .map_err(std::io::Error::other)?;
                    } else {
                        writer
                            .start_file(name, options)
                            .map_err(std::io::Error::other)?;
                        writer.write_all(component.bytes.as_slice())?;
                    }
                }
                let bytes = writer.finish().map_err(std::io::Error::other)?.into_inner();
                total = bytes.len() as u64;
                file.write_all(&bytes)
            })
            .map_err(|e| format!("pbix_save_error: {e}"))?;
        Ok(total)
    }

    pub fn close(&self, id: &str) -> Result<bool, String> {
        self.sessions
            .lock()
            .map_err(|_| "session_lock_error: PBIX session registry poisoned".to_string())?
            .remove(id)
            .map(|_| true)
            .ok_or_else(|| "session_not_found: unknown PBIX session_id".into())
    }

    fn package(&self, id: &str) -> Result<Package, String> {
        self.sessions
            .lock()
            .map_err(|_| "session_lock_error: PBIX session registry poisoned".to_string())?
            .get(id)
            .map(|p| Package {
                source_path: p.source_path.clone(),
                components: p.components.clone(),
                original_bytes: p.original_bytes,
                dirty: p.dirty,
            })
            .ok_or_else(|| "session_not_found: unknown PBIX session_id".into())
    }
}

fn info(id: &str, p: &Package) -> PbixInfo {
    PbixInfo {
        session_id: id.into(),
        source_path: p.source_path.to_string_lossy().into_owned(),
        package_bytes: p.original_bytes,
        component_count: p.components.len(),
        components: p.components.keys().cloned().collect(),
        dirty: p.dirty,
        capabilities: vec![
            "zip package inspection",
            "component extraction and reading",
            "text replacement for Report, Metadata, and DiagramLayout",
            "save to a new PBIX path",
            "DataModel remains opaque",
        ],
    }
}

fn validate_components(components: &BTreeMap<String, Component>) -> ValidationReport {
    let files: HashSet<_> = components
        .iter()
        .filter(|(_, c)| !c.directory)
        .map(|(n, _)| n.as_str())
        .collect();
    let expected = ["[Content_Types].xml", "Version", "DataModel"];
    let markers: Vec<_> = expected
        .iter()
        .filter(|n| files.contains(**n))
        .map(|n| n.to_string())
        .collect();
    let missing: Vec<_> = expected
        .iter()
        .filter(|n| !files.contains(**n))
        .map(|n| n.to_string())
        .collect();
    let total = components.values().map(|c| c.bytes.len() as u64).sum();
    let mut errors = Vec::new();
    if !files.contains("[Content_Types].xml") {
        errors.push("missing [Content_Types].xml".into());
    }
    if !files.contains("Version") {
        errors.push("missing Version".into());
    }
    if !files.contains("DataModel") {
        errors.push("missing DataModel".into());
    }
    let valid_package = errors.is_empty();
    ValidationReport {
        valid_zip: true,
        valid_package,
        pbix_markers: markers,
        missing_markers: missing,
        component_count: components.len(),
        total_uncompressed_bytes: total,
        errors,
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = ((chunk[0] as u32) << 16)
            | ((chunk.get(1).copied().unwrap_or(0) as u32) << 8)
            | chunk.get(2).copied().unwrap_or(0) as u32;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}
