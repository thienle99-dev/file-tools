use crate::features::prelude::*;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, JsonSchema)]
struct Source {
    model_path: String,
}
#[derive(Deserialize, JsonSchema)]
struct Doc {
    model_path: String,
    output_path: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
struct Diff {
    left_path: String,
    right_path: String,
}
fn result(v: Result<Value, String>) -> Json<Value> {
    match v {
        Ok(v) => Json(json!({"success":true,"result":v})),
        Err(e) => Json(json!({"success":false,"error":e})),
    }
}
fn tables(m: &Value) -> Vec<Value> {
    m.get("tables")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}
fn relationships(m: &Value) -> Vec<Value> {
    m.get("relationships")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}
fn endpoint(r: &Value, keys: &[&str]) -> Option<String> {
    r.as_object()?
        .iter()
        .find(|(k, _)| keys.iter().any(|x| k.eq_ignore_ascii_case(x)))?
        .1
        .as_str()
        .map(str::to_owned)
}
fn connected(m: &Value) -> (std::collections::HashSet<String>, Vec<Value>) {
    let rs = relationships(m);
    let mut c = std::collections::HashSet::new();
    for r in &rs {
        for keys in [
            ["fromTable", "sourceTable", "source"],
            ["toTable", "targetTable", "target"],
        ] {
            if let Some(s) = endpoint(r, &keys) {
                c.insert(s);
            }
        }
    }
    (c, rs)
}

#[tool_router(router=tool_router_powerbi_model,vis="pub(crate)")]
impl FileToolsServer {
    #[tool(
        description = "Explore tables, columns, measures, relationships, and parser diagnostics in a TMDL, TMSL/model.bim, or PBIP semantic model."
    )]
    async fn powerbi_model_explorer(&self, Parameters(p): Parameters<Source>) -> Json<Value> {
        result(super::load(&p.model_path))
    }
    #[tool(
        description = "Analyze relationship endpoints, cardinality and filter direction, and identify tables without relationships. Static checks flag possible ambiguity for review."
    )]
    async fn powerbi_relationship_analyzer(
        &self,
        Parameters(p): Parameters<Source>,
    ) -> Json<Value> {
        result(super::load(&p.model_path).map(|m|{let (c,rs)=connected(&m);let disconnected=tables(&m).into_iter().filter(|t|t.get("name").and_then(Value::as_str).is_some_and(|n|!c.contains(n))).collect::<Vec<_>>();let possible=rs.iter().filter(|r|{let card=r.get("fromCardinality").or_else(||r.get("toCardinality")).and_then(Value::as_str).is_some_and(|s|s.eq_ignore_ascii_case("many"));let both=r.get("crossFilteringBehavior").and_then(Value::as_str).is_some_and(|s|s.to_lowercase().contains("both"));card&&both}).cloned().collect::<Vec<_>>();json!({"relationships":rs,"disconnected_tables":disconnected,"possible_ambiguous_filtering":possible,"diagnostics":m.get("diagnostics")})}))
    }
    #[tool(
        description = "List measures and infer static report usage from PBIR or PBIR-Legacy definitions when available."
    )]
    async fn powerbi_measure_analyzer(&self, Parameters(p): Parameters<Source>) -> Json<Value> {
        result(super::load(&p.model_path).map(
            |m| json!({"measures":super::measure_usage(&m),"diagnostics":m.get("diagnostics")}),
        ))
    }
    #[tool(
        description = "Generate a Markdown data dictionary; writes atomically only when output_path is provided."
    )]
    async fn powerbi_model_documenter(&self, Parameters(p): Parameters<Doc>) -> Json<Value> {
        result((|| {
            let m = super::load(&p.model_path)?;
            let mut md = String::from("# Power BI data dictionary\n\n");
            for t in tables(&m) {
                let n = t.get("name").and_then(Value::as_str).unwrap_or("(unnamed)");
                md.push_str(&format!(
                    "## {}\n\n| Object | Name | Data type | Expression |\n|---|---|---|---|\n",
                    n.replace('|', "\\|")
                ));
                for k in ["columns", "measures"] {
                    if let Some(a) = t.get(k).and_then(Value::as_array) {
                        for o in a {
                            let cell = |k: &str| {
                                o.get(k)
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .replace('|', "\\|")
                                    .replace('\n', " ")
                            };
                            md.push_str(&format!(
                                "| {k} | {} | {} | {} |\n",
                                cell("name"),
                                cell("dataType"),
                                cell("expression")
                            ));
                        }
                    }
                }
                md.push('\n');
            }
            let written = if let Some(path) = p.output_path.as_deref() {
                crate::features::structured::write_text(
                    self.coordinator(),
                    std::path::Path::new(path),
                    &md,
                )?;
                Some(path)
            } else {
                None
            };
            Ok(json!({"markdown":md,"written":written,"diagnostics":m.get("diagnostics")}))
        })())
    }
    #[tool(
        description = "Run heuristic static checks for disconnected tables, duplicate column names, and iterator usage; findings include evidence and limitations."
    )]
    async fn powerbi_model_linter(&self, Parameters(p): Parameters<Source>) -> Json<Value> {
        result(super::load(&p.model_path).map(|m| {
   let (connected_tables,_)=connected(&m);
   let mut findings=Vec::new();
   for table in tables(&m) {
    let table_name=table.get("name").and_then(Value::as_str).unwrap_or("");
    if !connected_tables.contains(table_name) { findings.push(json!({"rule":"disconnected_table","severity":"warning","object":table_name,"evidence":"No relationship endpoint found"})); }
    let mut seen=std::collections::HashSet::new();
    if let Some(columns)=table.get("columns").and_then(Value::as_array) {
     for column in columns {
      if let Some(name)=column.get("name").and_then(Value::as_str) {
       if !seen.insert(name.to_lowercase()) { findings.push(json!({"rule":"duplicate_column_name","severity":"info","object":format!("{table_name}.{name}"),"evidence":"Column name repeats in the same table"})); }
      }
     }
    }
    if let Some(measures)=table.get("measures").and_then(Value::as_array) {
     for measure in measures {
      if let (Some(name),Some(expression))=(measure.get("name").and_then(Value::as_str),measure.get("expression").and_then(Value::as_str)) {
       for iterator in ["SUMX(","AVERAGEX(","MINX(","MAXX(","COUNTX("] {
        if expression.to_uppercase().contains(iterator) { findings.push(json!({"rule":"iterator_review","severity":"info","object":format!("{table_name}.{name}"),"evidence":format!("Expression contains {iterator}; this may be necessary and requires semantic review")})); break; }
       }
      }
     }
    }
   }
   json!({"findings":findings,"diagnostics":m.get("diagnostics"),"limitations":"Static heuristics cannot prove that a column or iterator is unnecessary, or establish runtime performance."})
  }))
    }
    #[tool(
        description = "Compare supported semantic model structures and report table, column, measure, and relationship changes."
    )]
    async fn powerbi_model_diff(&self, Parameters(p): Parameters<Diff>) -> Json<Value> {
        result((|| {
            let a = super::load(&p.left_path)?;
            let b = super::load(&p.right_path)?;
            let mut changes = Vec::new();
            let index = |m: &Value| {
                let mut x = std::collections::BTreeMap::<String, Value>::new();
                for t in tables(m) {
                    let tn = t.get("name").and_then(Value::as_str).unwrap_or("");
                    x.insert(format!("table:{tn}"), json!({"name":tn}));
                    for k in ["columns", "measures"] {
                        if let Some(os) = t.get(k).and_then(Value::as_array) {
                            for o in os {
                                let n = o.get("name").and_then(Value::as_str).unwrap_or("");
                                x.insert(format!("{}:{tn}.{n}", &k[..k.len() - 1]), o.clone());
                            }
                        }
                    }
                }
                for (i, r) in relationships(m).into_iter().enumerate() {
                    x.insert(format!("relationship:{i}"), r);
                }
                x
            };
            let (ai, bi) = (index(&a), index(&b));
            for k in ai
                .keys()
                .chain(bi.keys())
                .collect::<std::collections::BTreeSet<_>>()
            {
                match (ai.get(k), bi.get(k)) {
                    (None, Some(v)) => changes.push(json!({"kind":"added","object":k,"after":v})),
                    (Some(v), None) => {
                        changes.push(json!({"kind":"removed","object":k,"before":v}))
                    }
                    (Some(x), Some(y)) if x != y => {
                        changes.push(json!({"kind":"modified","object":k,"before":x,"after":y}))
                    }
                    _ => {}
                }
            }
            Ok(
                json!({"equal":changes.is_empty(),"changes":changes,"diagnostics":{"left":a.get("diagnostics"),"right":b.get("diagnostics")}}),
            )
        })())
    }
}
pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<FileToolsServer> {
    FileToolsServer::tool_router_powerbi_model() + super::dax_tools::router()
}
