//! Read-only inspection of static Power BI semantic model metadata.
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub mod dax;
pub mod dax_tools;
pub mod tools;

pub fn registrations() -> Vec<crate::server::ToolRegistration> {
    crate::server::registrations_for(
        tools::router()
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string()),
        "powerbi_model",
    )
}

fn key<'a>(v: &'a Value, wanted: &str) -> Option<&'a Value> {
    v.as_object()?
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(wanted))
        .map(|(_, v)| v)
}
fn array(v: Option<&Value>) -> Vec<Value> {
    v.and_then(Value::as_array).cloned().unwrap_or_default()
}
fn strv(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str)
}
fn normalize_tmsl(raw: &Value) -> Value {
    let model = key(raw, "model")
        .or_else(|| key(key(raw, "database").unwrap_or(raw), "model"))
        .unwrap_or(raw);
    let tables = array(key(model, "tables")).into_iter().map(|t| json!({
        "name": strv(key(&t,"name")).unwrap_or(""),
        "columns": array(key(&t,"columns")).into_iter().map(|c| json!({"name":strv(key(&c,"name")).unwrap_or(""),"dataType":key(&c,"dataType"),"expression":key(&c,"expression")})).collect::<Vec<_>>(),
        "measures": array(key(&t,"measures")).into_iter().map(|m| json!({"name":strv(key(&m,"name")).unwrap_or(""),"expression":key(&m,"expression")})).collect::<Vec<_>>(),
    })).collect::<Vec<_>>();
    json!({"tables":tables,"relationships":array(key(model,"relationships")),"diagnostics":[]})
}

fn collect_tmdl(path: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    for e in fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))? {
        let p = e.map_err(|e| e.to_string())?.path();
        if p.is_dir() {
            collect_tmdl(&p, files)?
        } else if p.extension().is_some_and(|x| x == "tmdl") {
            files.push(p)
        }
    }
    Ok(())
}
fn unquote(s: &str) -> String {
    s.trim().trim_matches('\'').replace("''", "'")
}
fn tmdl(path: &Path) -> Result<Value, String> {
    let mut files = Vec::new();
    if path.is_dir() {
        collect_tmdl(path, &mut files)?
    } else {
        files.push(path.to_path_buf())
    };
    let mut tables: Vec<Value> = Vec::new();
    let mut relationships = Vec::new();
    let mut diagnostics = Vec::new();
    for f in files {
        let src = fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        let mut current: Option<Value> = None;
        let mut current_measure: Option<usize> = None;
        let mut relationship: Option<Value> = None;
        for (i, line) in src.lines().enumerate() {
            let x = line.trim();
            if x.starts_with("relationship ") {
                if let Some(r) = relationship.take() {
                    relationships.push(r);
                }
                relationship = Some(
                    json!({"name":unquote(x.trim_start_matches("relationship ")),"file":f.display().to_string()}),
                );
                continue;
            }
            if let Some((field, value)) = x.split_once(':') {
                if let Some(r) = relationship.as_mut() {
                    let field = field.trim();
                    let value = unquote(value);
                    r[field] = json!(value);
                    if field.eq_ignore_ascii_case("fromColumn")
                        || field.eq_ignore_ascii_case("toColumn")
                    {
                        if let Some((table, _)) = value.split_once('.') {
                            let table = unquote(table);
                            let key = if field.eq_ignore_ascii_case("fromColumn") {
                                "fromTable"
                            } else {
                                "toTable"
                            };
                            r[key] = json!(table);
                        }
                    }
                    continue;
                }
            }
            if let Some(n) = x.strip_prefix("table ") {
                if let Some(t) = current.take() {
                    tables.push(t)
                }
                current = Some(json!({"name":unquote(n),"columns":[],"measures":[]}));
                current_measure = None;
            } else if let Some(n) = x.strip_prefix("column ") {
                current_measure = None;
                if let Some(t) = current.as_mut() {
                    t["columns"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"name":unquote(n)}));
                }
            } else if let Some(n) = x.strip_prefix("measure ") {
                if let Some(t) = current.as_mut() {
                    let (name, expr) = n.split_once('=').unwrap_or((n, ""));
                    t["measures"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"name":unquote(name),"expression":expr.trim()}));
                    current_measure = Some(t["measures"].as_array().unwrap().len() - 1);
                }
            } else if [
                "partition ",
                "hierarchy ",
                "calculationGroup ",
                "culture ",
                "role ",
                "annotation ",
                "ref ",
            ]
            .iter()
            .any(|p| x.starts_with(p))
            {
                current_measure = None;
                diagnostics.push(json!({"file":f,"line":i+1,"message":"TMDL construct is outside core table, column, measure, or relationship coverage","text":x}));
            } else if !x.is_empty() && !x.contains(':') {
                if let (Some(t), Some(index)) = (current.as_mut(), current_measure) {
                    if let Some(expression) = t["measures"][index]["expression"]
                        .as_str()
                        .map(str::to_owned)
                    {
                        t["measures"][index]["expression"] = json!(if expression.is_empty() {
                            x.to_string()
                        } else {
                            format!("{expression}\n{x}")
                        });
                    }
                }
            }
        }
        if let Some(t) = current {
            tables.push(t)
        }
        if let Some(r) = relationship {
            relationships.push(r);
        }
    }
    Ok(json!({"tables":tables,"relationships":relationships,"diagnostics":diagnostics}))
}

fn read_json(path: &Path) -> Result<Value, String> {
    let b = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&b).map_err(|e| format!("{}: invalid JSON: {e}", path.display()))
}
fn find_file(root: &Path, name: &str) -> Option<PathBuf> {
    if !root.is_dir() {
        return None;
    }
    for e in fs::read_dir(root).ok()? {
        let p = e.ok()?.path();
        if p.file_name().is_some_and(|n| n == name) {
            return Some(p);
        }
        if p.is_dir() {
            if let Some(v) = find_file(&p, name) {
                return Some(v);
            }
        }
    }
    None
}
fn resolve_pbip(path: &Path) -> Result<(Value, Option<PathBuf>, Vec<Value>), String> {
    let project = read_json(path)?;
    let root = path.parent().unwrap_or(Path::new("."));
    let mut diagnostics = Vec::new();
    let model_ref = key(&project, "semanticModel").cloned().or_else(|| {
        find_file(root, "definition.pbir")
            .and_then(|p| read_json(&p).ok())
            .and_then(|v| key(&v, "datasetReference").cloned())
    });
    let rel = model_ref
        .as_ref()
        .and_then(|v| key(v, "byPath"))
        .and_then(|v| key(v, "path"))
        .and_then(Value::as_str);
    let candidates = rel
        .map(|r| {
            vec![
                root.join(r),
                root.join(r).join("definition"),
                root.join(r).join("model.bim"),
            ]
        })
        .unwrap_or_default();
    let model_path = candidates
        .into_iter()
        .find(|p| p.exists())
        .or_else(|| find_file(root, "model.bim"))
        .or_else(|| {
            find_file(root, "definition.pbism")
                .and_then(|p| p.parent().map(|p| p.join("definition")))
        });
    let model_path=model_path.ok_or_else(||"PBIP semantic model definition was not found (byPath/model.bim/TMDL definition). byConnection and live XMLA are unsupported.".to_string())?;
    let mut model = load_path(&model_path)?;
    let report_file = find_file(root, "report.json");
    let pbir = find_file(root, "definition.pbir");
    let report = report_file.or(pbir.clone());
    if let Some(r) = report.as_ref() {
        let mut report_data = Vec::new();
        if let Some(dir) = r.parent() {
            collect_json(dir, &mut report_data);
        }
        if !report_data.is_empty() {
            model["report_definition"] = Value::Array(report_data);
        }
    } else {
        diagnostics.push(json!({"message":"No PBIR or PBIR-Legacy report definition found; measure usage is unknown."}));
    }
    Ok((model, report, diagnostics))
}
fn collect_json(path: &Path, out: &mut Vec<Value>) {
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                collect_json(&p, out);
            } else if p.extension().is_some_and(|e| e == "json") {
                if let Ok(v) = read_json(&p) {
                    out.push(v);
                }
            }
        }
    }
}
fn load_path(p: &Path) -> Result<Value, String> {
    if p.is_dir() {
        if let Some(bim) = find_file(p, "model.bim") {
            return load_path(&bim);
        }
        if let Some(d) = find_file(p, "definition") {
            return tmdl(&d);
        }
        return tmdl(p);
    }
    match p.extension().and_then(|x|x.to_str()).unwrap_or("") {"bim"=>Ok(normalize_tmsl(&read_json(p)?)),"tmdl"=>tmdl(p),"json"=>Ok(normalize_tmsl(&read_json(p)?)),"pbix"=>Err("PBIX embedded model extraction is unsupported; provide TMDL, model.bim, or PBIP source files.".into()),_=>Err(format!("unsupported model source: {}",p.display()))}
}
pub fn load(path: &str) -> Result<Value, String> {
    let p = Path::new(path);
    if p.extension().is_some_and(|x| x == "pbip") {
        return resolve_pbip(p).map(|x| x.0);
    }
    load_path(p)
}

pub fn measure_usage(model: &Value) -> Vec<Value> {
    let mut refs = Vec::new();
    if let Some(report) = model.get("report_definition") {
        let mut stack = vec![report];
        while let Some(v) = stack.pop() {
            match v {
                Value::String(s) => refs.push(s.clone()),
                Value::Array(a) => stack.extend(a),
                Value::Object(o) => stack.extend(o.values()),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for t in array(model.get("tables")) {
        for m in array(t.get("measures")) {
            let name = strv(m.get("name")).unwrap_or("");
            let table = strv(t.get("name")).unwrap_or("");
            let needle = format!("{table}.{name}");
            let used = refs
                .iter()
                .any(|s| s.contains(&needle) || s.contains(&format!("[{name}]")));
            out.push(json!({"table":table,"measure":m,"usage":if used{"referenced"}else if model.get("report_definition").is_some(){"not_found"}else{"unknown"}}));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_tmsl_core_objects() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("model.bim");
        fs::write(&path, r#"{"model":{"tables":[{"name":"Sales","columns":[{"name":"Amount","dataType":"double"}],"measures":[{"name":"Total","expression":"SUM(Sales[Amount])"}]}],"relationships":[]}}"#).unwrap();
        let model = load_path(&path).unwrap();
        assert_eq!(model["tables"][0]["name"], "Sales");
        assert_eq!(model["tables"][0]["columns"][0]["name"], "Amount");
        assert_eq!(model["tables"][0]["measures"][0]["name"], "Total");
    }

    #[test]
    fn loads_tmdl_and_reports_unknown_constructs() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("Sales.tmdl"), "table Sales\n    column Amount\n    measure Total =\n        SUM(Sales[Amount])\n        formatString: #,##0\n    partition Sales = m\n").unwrap();
        let model = tmdl(dir.path()).unwrap();
        assert_eq!(model["tables"][0]["name"], "Sales");
        assert_eq!(model["tables"][0]["measures"][0]["name"], "Total");
        assert!(model["tables"][0]["measures"][0]["expression"]
            .as_str()
            .unwrap()
            .contains("SUM(Sales[Amount])"));
        assert_eq!(model["diagnostics"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn pbip_loads_model_and_scans_legacy_report_usage() {
        let dir = tempfile::tempdir().unwrap();
        let semantic = dir.path().join("Demo.SemanticModel");
        fs::create_dir_all(&semantic).unwrap();
        fs::write(semantic.join("model.bim"), r#"{"model":{"tables":[{"name":"Sales","measures":[{"name":"Total","expression":"1"}]}]}}"#).unwrap();
        fs::write(dir.path().join("Demo.Report.pbip"), r#"{"version":"1.0"}"#).unwrap();
        fs::write(
            dir.path().join("report.json"),
            r#"{"visualContainers":[{"config":"Sales.Total"}]}"#,
        )
        .unwrap();
        let model = load(dir.path().join("Demo.Report.pbip").to_str().unwrap()).unwrap();
        assert_eq!(measure_usage(&model)[0]["usage"], "referenced");
    }
}
