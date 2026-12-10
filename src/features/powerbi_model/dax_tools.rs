use crate::features::prelude::*;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    env,
    time::{Duration, Instant},
};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ModelInput {
    model_path: String,
    measure: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GenerateInput {
    model_path: String,
    business_requirement: String,
    operation: Option<String>,
    table: Option<String>,
    column: Option<String>,
    measure_name: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SqlInput {
    expression: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct QueryInput {
    dataset_id: String,
    group_id: Option<String>,
    query: Option<String>,
    baseline_query: Option<String>,
    optimized_query: Option<String>,
    timeout_seconds: Option<u64>,
    repetitions: Option<usize>,
}

fn result(v: Result<Value, String>) -> Json<Value> {
    match v {
        Ok(v) => Json(json!({"success":true,"result":v})),
        Err(e) => Json(json!({"success":false,"error":e})),
    }
}
fn scan_measures(model: &Value, requested: Option<&str>) -> Result<Value, String> {
    let ms = model
        .get("tables")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|t| {
            let tn = t.get("name").and_then(Value::as_str).unwrap_or("");
            t.get("measures")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(move |m| {
                    let n = m.get("name")?.as_str()?;
                    let e = m.get("expression").and_then(Value::as_str).unwrap_or("");
                    Some((tn, n, e))
                })
        })
        .collect::<Vec<_>>();
    if let Some(name) = requested {
        if !ms.iter().any(|(table, n, _)| {
            n.eq_ignore_ascii_case(name) || format!("{table}[{n}]").eq_ignore_ascii_case(name)
        }) {
            return Err(format!("measure_not_found: {name}"));
        }
    }
    Ok(json!(ms))
}
fn validate_guid(value: &str, label: &str) -> Result<(), String> {
    let bytes = value.as_bytes();
    if bytes.len() != 36
        || ![8, 13, 18, 23].iter().all(|i| bytes[*i] == b'-')
        || !bytes
            .iter()
            .enumerate()
            .all(|(i, b)| [8, 13, 18, 23].contains(&i) || b.is_ascii_hexdigit())
    {
        return Err(format!("invalid_{label}: expected a UUID"));
    }
    Ok(())
}
fn validate_dax(query: &str) -> Result<(), String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("query_must_not_be_empty".into());
    }
    if q.len() > 50_000 {
        return Err("query_too_large: maximum is 50000 bytes".into());
    }
    let upper = q.to_ascii_uppercase();
    let first = upper.split_whitespace().next().unwrap_or("");
    let has_evaluate_line = upper
        .lines()
        .any(|line| line.split_whitespace().next() == Some("EVALUATE"));
    if !matches!(first, "EVALUATE" | "DEFINE") || !has_evaluate_line {
        return Err("query_must_be_a_DAX_query_starting_with_EVALUATE_or_DEFINE_EVALUATE".into());
    }
    Ok(())
}
const MAX_RESPONSE_BYTES: usize = 1_000_000;
async fn execute_once(
    dataset: &str,
    group: Option<&str>,
    query: &str,
    token: &str,
    timeout: Duration,
) -> Result<(Value, u128), String> {
    validate_dax(query)?;
    let url = if let Some(group) = group {
        format!(
            "https://api.powerbi.com/v1.0/myorg/groups/{group}/datasets/{dataset}/executeQueries"
        )
    } else {
        format!("https://api.powerbi.com/v1.0/myorg/datasets/{dataset}/executeQueries")
    };
    let started = Instant::now();
    let response = tokio::time::timeout(timeout, async {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|_| "powerbi_http_client_error".to_string())?;
        let response = client
            .post(url)
            .bearer_auth(token)
            .json(&json!({"queries":[{"query":query}],"serializerSettings":{"includeNulls":true}}))
            .send()
            .await
            .map_err(|e| {
                format!(
                    "powerbi_request_failed: {}",
                    if e.is_timeout() {
                        "timeout"
                    } else {
                        "network error"
                    }
                )
            })?;
        let status = response.status();
        let mut stream = response.bytes_stream();
        let mut body = Vec::new();
        use futures_util::StreamExt;
        while let Some(part) = stream.next().await {
            let part = part.map_err(|_| "powerbi_response_read_failed".to_string())?;
            if body.len() + part.len() > MAX_RESPONSE_BYTES {
                return Err("powerbi_response_too_large: maximum is 1000000 bytes".to_string());
            }
            body.extend_from_slice(&part);
        }
        if !status.is_success() {
            let details = String::from_utf8_lossy(&body).replace(token, "[redacted]");
            return Err(format!(
                "powerbi_http_error: status {status}; response {}",
                details.chars().take(1000).collect::<String>()
            ));
        }
        serde_json::from_slice::<Value>(&body)
            .map_err(|_| "powerbi_response_invalid_json".to_string())
    })
    .await
    .map_err(|_| "powerbi_request_timeout".to_string())??;
    Ok((response, started.elapsed().as_millis()))
}
fn median(mut values: Vec<u128>) -> u128 {
    values.sort_unstable();
    values[values.len() / 2]
}

#[tool_router(router=tool_router_powerbi_dax,vis="pub(crate)")]
impl FileToolsServer {
    #[tool(
        description = "Return a structured, heuristic explanation of a measure's DAX expression, functions, and referenced measures."
    )]
    async fn powerbi_dax_explainer(&self, Parameters(p): Parameters<ModelInput>) -> Json<Value> {
        result(super::load(&p.model_path).and_then(|m| {
            scan_measures(&m, p.measure.as_deref())?;
            Ok(crate::features::powerbi_model::dax::explain(
                &m,
                p.measure.as_deref(),
            ))
        }))
    }
    #[tool(
        description = "Review DAX measures for structural errors and logic/performance patterns that need inspection; findings include evidence and are heuristic."
    )]
    async fn powerbi_dax_reviewer(&self, Parameters(p): Parameters<ModelInput>) -> Json<Value> {
        result(super::load(&p.model_path).and_then(|m| {
            scan_measures(&m, p.measure.as_deref())?;
            Ok(crate::features::powerbi_model::dax::review(
                &m,
                p.measure.as_deref(),
            ))
        }))
    }
    #[tool(
        description = "Suggest cautious optimization checks for measures using iterators, FILTER, ADDCOLUMNS, or nested CALCULATE; does not claim unproven rewrites are equivalent."
    )]
    async fn powerbi_dax_optimizer(&self, Parameters(p): Parameters<ModelInput>) -> Json<Value> {
        result(super::load(&p.model_path).and_then(|m| {
            scan_measures(&m, p.measure.as_deref())?;
            Ok(crate::features::powerbi_model::dax::optimize(
                &m,
                p.measure.as_deref(),
            ))
        }))
    }
    #[tool(
        description = "Infer a simple DAX measure template from a business requirement when the operation and model objects are unambiguous; returns clarification questions when inference is uncertain."
    )]
    async fn powerbi_dax_generator(&self, Parameters(p): Parameters<GenerateInput>) -> Json<Value> {
        result(super::load(&p.model_path).and_then(|m| {
            crate::features::powerbi_model::dax::generate_from_requirement(
                &m,
                &p.business_requirement,
                p.operation.as_deref(),
                p.table.as_deref(),
                p.column.as_deref(),
                p.measure_name.as_deref(),
            )
        }))
    }
    #[tool(
        description = "Build a measure dependency graph by matching bracket references to measures in a static semantic model."
    )]
    async fn powerbi_dax_dependency(&self, Parameters(p): Parameters<ModelInput>) -> Json<Value> {
        result(
            super::load(&p.model_path).map(|m| crate::features::powerbi_model::dax::dependency(&m)),
        )
    }
    #[tool(
        description = "Translate only a conservative subset of native DAX aggregations to SQL; reports unsupported expressions without guessing."
    )]
    async fn powerbi_dax_to_sql(&self, Parameters(p): Parameters<SqlInput>) -> Json<Value> {
        Json(crate::features::powerbi_model::dax::to_sql(&p.expression))
    }
    #[tool(
        description = "Run a read-only DAX query against Power BI Service Execute Queries API. Configure POWERBI_ACCESS_TOKEN; optionally provide before/after queries to compare elapsed time and results."
    )]
    async fn powerbi_dax_query_runner(&self, Parameters(p): Parameters<QueryInput>) -> Json<Value> {
        result(async {
            validate_guid(&p.dataset_id,"dataset_id")?;if let Some(g)=p.group_id.as_deref(){validate_guid(g,"group_id")?}
            let token=env::var("POWERBI_ACCESS_TOKEN").map_err(|_|"missing_POWERBI_ACCESS_TOKEN".to_string())?;if token.trim().is_empty(){return Err("missing_POWERBI_ACCESS_TOKEN".into())}
            let timeout=Duration::from_secs(p.timeout_seconds.unwrap_or(30).clamp(1,60));
            match (p.query.as_deref(),p.baseline_query.as_deref(),p.optimized_query.as_deref()) {
                (Some(query),None,None)=>{let (result,elapsed)=execute_once(&p.dataset_id,p.group_id.as_deref(),query,&token,timeout).await?;Ok(json!({"data":result,"elapsed_ms":elapsed,"read_only":true}))}
                (None,Some(before),Some(after))=>{
                    validate_dax(before)?;validate_dax(after)?;let n=p.repetitions.unwrap_or(1).clamp(1,5);let mut before_times=Vec::new();let mut after_times=Vec::new();let mut before_result=Value::Null;let mut after_result=Value::Null;
                    for _ in 0..n {let (v,t)=execute_once(&p.dataset_id,p.group_id.as_deref(),before,&token,timeout).await?;before_result=v;before_times.push(t);let (v,t)=execute_once(&p.dataset_id,p.group_id.as_deref(),after,&token,timeout).await?;after_result=v;after_times.push(t);}
                    let bm=median(before_times.clone());let am=median(after_times.clone());Ok(json!({"benchmark":{"repetitions":n,"baseline_elapsed_ms":before_times,"candidate_elapsed_ms":after_times,"baseline_median_ms":bm,"candidate_median_ms":am,"candidate_faster_by_ms":bm as i128-am as i128,"results_equal":before_result==after_result,"baseline_result":before_result,"candidate_result":after_result,"note":"Sequential REST timings include network latency and service load; this is not an isolated engine benchmark."},"read_only":true}))
                }
                _=>Err("provide either query, or both baseline_query and optimized_query".into())
            }
        }.await)
    }
    #[tool(
        description = "Generate DAX query templates to test a measure's current value, blank behavior, and consistency across evaluation contexts; expected business values must be supplied separately."
    )]
    async fn powerbi_dax_test_generator(
        &self,
        Parameters(p): Parameters<ModelInput>,
    ) -> Json<Value> {
        result(super::load(&p.model_path).and_then(|m|{let ms=scan_measures(&m,p.measure.as_deref())?;let cases=ms.as_array().into_iter().flatten().map(|row|{let table=row[0].as_str().unwrap_or("");let name=row[1].as_str().unwrap_or("");json!({"measure":format!("{table}[{name}]"),"tests":[{"case":"evaluate_current_value","query":format!("EVALUATE ROW(\"value\", [{name}])"),"assertion":"Compare with an independently calculated expected value."},{"case":"blank_behavior","query":format!("EVALUATE ROW(\"is_blank\", ISBLANK([{name}]))"),"assertion":"Confirm blank behavior matches the business definition."},{"case":"filter_context","query":format!("EVALUATE SUMMARIZECOLUMNS(\"value\", [{name}])"),"assertion":"Compare results under representative filter contexts."}]})}).collect::<Vec<_>>();Ok(json!({"test_cases":cases,"note":"Templates do not invent expected values; supply trusted fixtures or business rules to make assertions executable."}))}))
    }
}

pub(crate) fn router() -> rmcp::handler::server::router::tool::ToolRouter<FileToolsServer> {
    FileToolsServer::tool_router_powerbi_dax()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn query_inputs_are_bounded_and_dax_only() {
        assert!(validate_dax("EVALUATE ROW(\"x\", 1)").is_ok());
        assert!(validate_dax("DEFINE MEASURE T[M] = 1\nEVALUATE ROW(\"x\", [M])").is_ok());
        assert!(validate_dax("SELECT * FROM T").is_err());
        assert!(validate_dax("EVALUATED ROW(\"x\", 1)").is_err());
        assert!(validate_dax(&("EVALUATE ".to_string() + &"x".repeat(50_001))).is_err());
    }
    #[test]
    fn identifiers_and_benchmark_count_are_bounded() {
        assert!(validate_guid("123e4567-e89b-12d3-a456-426614174000", "dataset_id").is_ok());
        assert!(validate_guid("https://example.invalid", "dataset_id").is_err());
        assert_eq!(median(vec![19, 4, 7]), 7);
    }
}
