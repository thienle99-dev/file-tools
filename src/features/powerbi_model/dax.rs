//! Conservative, evidence-based DAX analysis for static model sources.
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Default)]
pub struct Scan {
    pub functions: Vec<String>,
    pub references: Vec<String>,
    pub balanced_parentheses: bool,
    pub unterminated_string: bool,
}

/// Scans useful DAX signals while skipping comments and quoted strings.
pub fn scan(expression: &str) -> Scan {
    let (mut functions, mut references) = (Vec::new(), Vec::new());
    let (mut depth, mut min_depth, mut i) = (0i32, 0i32, 0usize);
    let bytes = expression.as_bytes();
    let mut unterminated_string = false;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
            }
            b'"' => {
                i += 1;
                let mut closed = false;
                while i < bytes.len() {
                    if bytes[i] == b'"' {
                        if bytes.get(i + 1) == Some(&b'"') {
                            i += 2;
                        } else {
                            i += 1;
                            closed = true;
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                unterminated_string |= !closed;
            }
            b'\'' => {
                i += 1;
                let mut closed = false;
                while i < bytes.len() {
                    if bytes[i] == b'\'' {
                        if bytes.get(i + 1) == Some(&b'\'') {
                            i += 2;
                        } else {
                            i += 1;
                            closed = true;
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                unterminated_string |= !closed;
            }
            b'[' => {
                if let Some(end) = bytes[i + 1..].iter().position(|b| *b == b']') {
                    references.push(expression[i + 1..i + 1 + end].to_string());
                    i += end + 2;
                } else {
                    i += 1;
                }
            }
            b'(' => {
                depth += 1;
                i += 1;
            }
            b')' => {
                depth -= 1;
                min_depth = min_depth.min(depth);
                i += 1;
            }
            b if b.is_ascii_alphabetic() || b == b'_' => {
                let start = i;
                i += 1;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let end = i;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if bytes.get(i) == Some(&b'(') {
                    functions.push(expression[start..end].to_ascii_uppercase());
                }
            }
            _ => i += 1,
        }
    }
    functions.sort();
    functions.dedup();
    references.sort_by_key(|s| s.to_ascii_lowercase());
    references.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    Scan {
        functions,
        references,
        balanced_parentheses: depth == 0 && min_depth >= 0,
        unterminated_string,
    }
}

fn measures(model: &Value) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for table in model
        .get("tables")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let tn = table.get("name").and_then(Value::as_str).unwrap_or("");
        for measure in table
            .get("measures")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let name = measure.get("name").and_then(Value::as_str).unwrap_or("");
            let expr = measure
                .get("expression")
                .and_then(Value::as_str)
                .unwrap_or("");
            out.push((tn.to_string(), name.to_string(), expr.to_string()));
        }
    }
    out
}
pub fn explain(model: &Value, requested: Option<&str>) -> Value {
    let all = measures(model);
    let rows=all.iter().filter(|(t,n,_)|requested.is_none_or(|r|n.eq_ignore_ascii_case(r)||format!("{t}[{n}]").eq_ignore_ascii_case(r))).map(|(table,name,expression)|{
        let scan=scan(expression);
        let local=scan.references.iter().filter(|r|all.iter().any(|(_,n,_)|n.eq_ignore_ascii_case(r))).cloned().collect::<Vec<_>>();
        json!({"table":table,"measure":name,"expression":expression,"functions":scan.functions,"referenced_measures":local,"referenced_objects":scan.references,"syntax_signals":{"balanced_parentheses":scan.balanced_parentheses,"unterminated_string":scan.unterminated_string},"note":"This is a static structural explanation; it does not evaluate filter context or data."})
    }).collect::<Vec<_>>();
    json!({"measures":rows})
}
pub fn review(model: &Value, requested: Option<&str>) -> Value {
    let all = measures(model);
    let findings=all.iter().filter(|(t,n,_)|requested.is_none_or(|r|n.eq_ignore_ascii_case(r)||format!("{t}[{n}]").eq_ignore_ascii_case(r))).flat_map(|(table,name,expression)|{
        let s=scan(expression); let mut f=Vec::new(); let object=format!("{table}[{name}]");
        if !s.balanced_parentheses {f.push(json!({"rule":"unbalanced_parentheses","severity":"error","object":object,"evidence":"Opening and closing parentheses are unbalanced."}));}
        if s.unterminated_string {f.push(json!({"rule":"unterminated_string","severity":"error","object":object,"evidence":"A quoted DAX string is not closed."}));}
        if expression.contains('/') && !expression.to_ascii_uppercase().contains("DIVIDE(") { f.push(json!({"rule":"division_zero_behavior","severity":"review","object":object,"evidence":"Expression contains the / operator","recommendation":"If this is arithmetic division, consider DIVIDE to define zero-denominator behavior."})); }
        for (token,rule,why) in [("FILTER(","filter_review","Check whether a direct CALCULATE filter argument can express this condition."),("SUMX(","iterator_review","Check whether a native aggregation can replace row-by-row iteration."),("ADDCOLUMNS(","table_expression_review","Check whether columns or calculations can be scoped more narrowly."),("CALCULATE(","calculate_review","Inspect nested context transitions and filter replacement/intersection semantics.")]{if expression.to_ascii_uppercase().contains(token){f.push(json!({"rule":rule,"severity":"review","object":object,"evidence":format!("Expression contains {token}"),"recommendation":why}));}}
        f
    }).collect::<Vec<_>>();
    json!({"findings":findings,"limitations":"Heuristics flag review areas; they do not prove a logical defect without model semantics and data."})
}
pub fn optimize(model: &Value, requested: Option<&str>) -> Value {
    let all = measures(model);
    let suggestions=all.iter().filter(|(t,n,_)|requested.is_none_or(|r|n.eq_ignore_ascii_case(r)||format!("{t}[{n}]").eq_ignore_ascii_case(r))).flat_map(|(table,name,expression)|{
        let upper=expression.to_ascii_uppercase();let mut v=Vec::new();let object=format!("{table}[{name}]");
        if upper.contains("SUMX("){v.push(json!({"object":object,"evidence":"Uses SUMX iterator","suggestion":"If the row expression is a single numeric column with no row-dependent logic, compare SUM(column) against SUMX(table, column).","safe_rewrite":null}));}
        if upper.contains("FILTER("){v.push(json!({"object":object,"evidence":"Uses FILTER","suggestion":"For simple column predicates, benchmark a direct CALCULATE filter argument; preserve existing filter semantics.","safe_rewrite":null}));}
        if upper.matches("CALCULATE(").count()>1 {v.push(json!({"object":object,"evidence":"Contains multiple CALCULATE calls","suggestion":"Review nested context transitions and whether filters can be combined without changing semantics.","safe_rewrite":null}));}
        if upper.contains("ADDCOLUMNS("){v.push(json!({"object":object,"evidence":"Uses ADDCOLUMNS","suggestion":"Check whether the expanded table is necessary or whether the expression can be computed in a narrower context.","safe_rewrite":null}));}
        v
    }).collect::<Vec<_>>();
    json!({"suggestions":suggestions,"note":"No replacement expression is emitted unless its equivalence can be established; benchmark candidates against identical data and filters."})
}
pub fn dependency(model: &Value) -> Value {
    let ms = measures(model);
    let names = ms
        .iter()
        .map(|(_, n, _)| n.to_ascii_lowercase())
        .collect::<BTreeSet<_>>();
    let mut graph = BTreeMap::<String, Vec<String>>::new();
    for (t, n, e) in &ms {
        let id = format!("{t}[{n}]");
        let refs = scan(e)
            .references
            .into_iter()
            .filter(|r| names.contains(&r.to_ascii_lowercase()))
            .collect::<Vec<_>>();
        graph.insert(id, refs);
    }
    let edges = graph
        .iter()
        .flat_map(|(from, rs)| rs.iter().map(move |to| json!({"from":from,"to":to})))
        .collect::<Vec<_>>();
    json!({"nodes":graph.keys().collect::<Vec<_>>(),"edges":edges,"ambiguities":ms.iter().map(|(_,n,_)|n).filter(|n|ms.iter().filter(|(_,m,_)|m.eq_ignore_ascii_case(n)).count()>1).collect::<BTreeSet<_>>(),"note":"Unqualified [Name] references are matched by measure name; duplicate names can make edges ambiguous."})
}
pub fn generate(
    model: &Value,
    operation: &str,
    table: &str,
    column: Option<&str>,
    measure_name: &str,
) -> Result<Value, String> {
    let op = operation.to_ascii_uppercase();
    let quoted_table = format!("'{}'", table.replace('\'', "''"));
    if !model
        .get("tables")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|t| {
            t.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| n.eq_ignore_ascii_case(table))
        })
    {
        return Err("table_not_found".into());
    }
    let expr = match op.as_str() {
        "COUNTROWS" => format!("COUNTROWS({quoted_table})"),
        "SUM" | "AVERAGE" | "MIN" | "MAX" | "DISTINCTCOUNT" => {
            let c = column.ok_or_else(|| format!("{op} requires a column"))?;
            let known = model
                .get("tables")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .find(|t| {
                    t.get("name")
                        .and_then(Value::as_str)
                        .is_some_and(|n| n.eq_ignore_ascii_case(table))
                })
                .ok_or("table_not_found")?;
            if !known
                .get("columns")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .any(|x| {
                    x.get("name")
                        .and_then(Value::as_str)
                        .is_some_and(|n| n.eq_ignore_ascii_case(c))
                })
            {
                return Err("column_not_found".into());
            }
            format!("{op}({quoted_table}[{}])", c.replace(']', "]]"))
        }
        _ => return Err(
            "unsupported_operation; supported: SUM, AVERAGE, MIN, MAX, DISTINCTCOUNT, COUNTROWS"
                .into(),
        ),
    };
    Ok(
        json!({"measure_name":measure_name,"expression":expr,"assumptions":["The requested operation matches the business definition.","No additional filters, row-level security rules, or blank handling were specified."],"validation":"Review against the model and business definition before use."}),
    )
}

/// Infer a small set of native aggregation templates from a business request.
/// Ambiguous semantics are returned as questions instead of guessed.
pub fn generate_from_requirement(
    model: &Value,
    requirement: &str,
    operation: Option<&str>,
    table: Option<&str>,
    column: Option<&str>,
    measure_name: Option<&str>,
) -> Result<Value, String> {
    let request = requirement.to_ascii_lowercase();
    let inferred_operation = operation.map(str::to_owned).or_else(|| {
        let candidates = [
            ("DISTINCTCOUNT", ["distinct", "unique"].as_slice()),
            ("AVERAGE", ["average", "avg", "mean"].as_slice()),
            (
                "COUNTROWS",
                ["count rows", "count records", "number of rows", "count "].as_slice(),
            ),
            ("SUM", ["sum", "total"].as_slice()),
            ("MIN", ["minimum", "min"].as_slice()),
            ("MAX", ["maximum", "max"].as_slice()),
        ];
        let found = candidates
            .iter()
            .filter(|(op, words)| {
                !(op.eq_ignore_ascii_case("SUM") && request.contains("count"))
                    && words.iter().any(|w| request.contains(w))
            })
            .map(|(op, _)| *op)
            .collect::<Vec<_>>();
        (found.len() == 1).then(|| found[0].to_string())
    });
    let tables = model
        .get("tables")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let table_candidates = tables
        .iter()
        .filter_map(|t| t.get("name").and_then(Value::as_str))
        .filter(|name| request.contains(&name.to_ascii_lowercase()))
        .collect::<Vec<_>>();
    let selected_table = table.map(str::to_owned).or_else(|| {
        if table_candidates.len() == 1 {
            Some(table_candidates[0].to_string())
        } else if table_candidates.is_empty() && tables.len() == 1 {
            tables[0]
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_owned)
        } else {
            None
        }
    });
    let selected_column = column.map(str::to_owned).or_else(|| {
        let table_value = selected_table.as_deref().and_then(|name| {
            tables.iter().find(|t| {
                t.get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
        });
        let candidates = table_value
            .and_then(|t| t.get("columns"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|c| c.get("name").and_then(Value::as_str))
            .filter(|name| request.contains(&name.to_ascii_lowercase()))
            .collect::<Vec<_>>();
        if candidates.len() == 1 {
            Some(candidates[0].to_string())
        } else if candidates.is_empty()
            && table_value
                .and_then(|t| t.get("columns"))
                .and_then(Value::as_array)
                .is_some_and(|a| a.len() == 1)
        {
            table_value
                .and_then(|t| t.get("columns"))?
                .as_array()?
                .first()?
                .get("name")?
                .as_str()
                .map(str::to_owned)
        } else {
            None
        }
    });
    let Some(op) = inferred_operation else {
        return Ok(
            json!({"generated":false,"business_requirement":requirement,"needs_clarification":["aggregation operation"],"supported_operations":["SUM","AVERAGE","MIN","MAX","DISTINCTCOUNT","COUNTROWS"],"note":"Operation inference uses keywords only; clarify the intended business definition."}),
        );
    };
    let Some(table_name) = selected_table else {
        return Ok(
            json!({"generated":false,"business_requirement":requirement,"operation":op,"candidate_tables":table_candidates,"needs_clarification":["table"],"note":"Could not uniquely map the requirement to a model table."}),
        );
    };
    let requires_column = !op.eq_ignore_ascii_case("COUNTROWS");
    if requires_column && selected_column.is_none() {
        return Ok(
            json!({"generated":false,"business_requirement":requirement,"operation":op,"table":table_name,"needs_clarification":["column"],"columns":tables.iter().find(|t|t.get("name").and_then(Value::as_str).is_some_and(|n|n.eq_ignore_ascii_case(&table_name))).and_then(|t|t.get("columns")).cloned().unwrap_or(json!([])),"note":"Could not uniquely map the requirement to a model column."}),
        );
    }
    let name = measure_name.unwrap_or({
        if requires_column {
            "GeneratedMeasure"
        } else {
            "GeneratedRowCount"
        }
    });
    let mut generated = generate(model, &op, &table_name, selected_column.as_deref(), name)?;
    generated["generated"] = json!(true);
    generated["business_requirement"] = json!(requirement);
    generated["inference"] = json!({"operation":op,"table":table_name,"column":selected_column,"confidence":"heuristic"});
    Ok(generated)
}
pub fn to_sql(expression: &str) -> Value {
    let re=Regex::new(r"(?i)^\s*(SUM|AVERAGE|MIN|MAX|DISTINCTCOUNT)\s*\(\s*'((?:[^']|'')+)'\s*\[([^\]]+)\]\s*\)\s*$").unwrap();
    if let Some(c) = re.captures(expression) {
        let op = c[1].to_ascii_uppercase();
        let table = c[2].replace("''", "'").replace(']', "]]");
        let column = c[3].replace(']', "]]");
        let sqlop = match op.as_str() {
            "AVERAGE" => "AVG",
            "DISTINCTCOUNT" => "COUNT(DISTINCT",
            _ => "",
        };
        let sql = if op == "DISTINCTCOUNT" {
            format!("SELECT COUNT(DISTINCT [{column}]) AS [Value] FROM [{table}]")
        } else {
            format!("SELECT {sqlop}([{column}]) AS [Value] FROM [{table}]")
        };
        return json!({"supported":true,"sql":sql,"assumptions":["SQL Server syntax.","No row-level security, relationships, or filter context is represented."],"limitations":["Only a single native aggregation expression is translated."]});
    }
    let rows = Regex::new(r"(?i)^\s*COUNTROWS\s*\(\s*'((?:[^']|'')+)'\s*\)\s*$").unwrap();
    if let Some(c) = rows.captures(expression) {
        return json!({"supported":true,"sql":format!("SELECT COUNT_BIG(*) AS [Value] FROM [{}]",c[1].replace("''","'").replace(']',"]]")),"assumptions":["SQL Server syntax.","No row-level security, relationships, or filter context is represented."],"limitations":["Only COUNTROWS over a physical table is translated."]});
    }
    json!({"supported":false,"sql":null,"reason":"Expression uses constructs outside the conservative translator subset; no SQL was generated."})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scanner_ignores_comments_and_string_literals() {
        let s = scan("IF ( [Net] > 0, \"FILTER(\" , SUMX(T, T[A]) ) // )");
        assert!(s.balanced_parentheses);
        assert_eq!(s.references, vec!["A", "Net"]);
        assert!(s.functions.contains(&"SUMX".into()));
    }
    #[test]
    fn sql_translation_rejects_filter_context() {
        assert_eq!(to_sql("SUM('Sales'[Amount])")["supported"], true);
        assert_eq!(
            to_sql("CALCULATE(SUM('Sales'[Amount]))")["supported"],
            false
        );
    }
    #[test]
    fn generator_validates_schema_objects() {
        let m = json!({"tables":[{"name":"Sales","columns":[{"name":"Amount"}]}]});
        assert_eq!(
            generate(&m, "SUM", "Sales", Some("Amount"), "Revenue").unwrap()["expression"],
            "SUM('Sales'[Amount])"
        );
        assert!(generate(&m, "SUM", "Sales", Some("Missing"), "X").is_err());
    }

    #[test]
    fn business_request_generates_only_when_operation_and_objects_are_clear() {
        let model = json!({"tables":[{"name":"Sales","columns":[{"name":"Revenue"}]}]});
        let generated =
            generate_from_requirement(&model, "Total revenue", None, None, None, None).unwrap();
        assert_eq!(generated["generated"], true);
        assert_eq!(generated["expression"], "SUM('Sales'[Revenue])");
        let unclear =
            generate_from_requirement(&model, "Performance", None, None, None, None).unwrap();
        assert_eq!(unclear["generated"], false);
        assert!(unclear["needs_clarification"].is_array());
    }
}
