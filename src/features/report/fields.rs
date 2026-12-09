//! Query and field model helpers.

use super::*;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub(crate) fn parse_query_fields(query: &Value) -> (Vec<Value>, Vec<Value>) {
    let mut selects = Vec::new();
    let mut filters = Vec::new();
    let mut queries = Vec::new();
    collect_queries(query, &mut queries);
    for query in queries {
        let aliases = query_aliases(query);
        if let Some(items) = query.get("Select").and_then(Value::as_array) {
            for item in items {
                if let Some(field) = field_from_any(item, &aliases) {
                    selects.push(field);
                }
            }
        }
        if let Some(where_clause) = query.get("Where") {
            collect_filter_fields(where_clause, &aliases, &mut filters);
        }
    }
    dedupe_fields(&mut selects);
    dedupe_fields(&mut filters);
    (selects, filters)
}

pub(crate) fn collect_queries<'a>(value: &'a Value, out: &mut Vec<&'a Value>) {
    if value.get("From").and_then(Value::as_array).is_some()
        && value.get("Select").and_then(Value::as_array).is_some()
    {
        out.push(value);
    }
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                if key != "Select" && key != "Where" {
                    collect_queries(child, out);
                }
            }
        }
        Value::Array(items) => {
            for child in items {
                collect_queries(child, out);
            }
        }
        _ => {}
    }
}

pub(crate) fn find_semantic_query(value: &Value) -> Option<&Value> {
    if value.get("From").and_then(Value::as_array).is_some()
        && value.get("Select").and_then(Value::as_array).is_some()
    {
        return Some(value);
    }
    match value {
        Value::Object(map) => map.values().find_map(find_semantic_query),
        Value::Array(items) => items.iter().find_map(find_semantic_query),
        _ => None,
    }
}

pub(crate) fn query_aliases(query: &Value) -> HashMap<String, String> {
    let mut aliases = HashMap::new();
    if let Some(from) = query.get("From").and_then(Value::as_array) {
        for entry in from {
            if let (Some(name), Some(entity)) = (
                entry.get("Name").and_then(Value::as_str),
                entry.get("Entity").and_then(Value::as_str),
            ) {
                aliases.insert(name.to_string(), entity.to_string());
            }
        }
    }
    aliases
}

pub(crate) fn field_from_any(value: &Value, aliases: &HashMap<String, String>) -> Option<Value> {
    if let Some(column) = value.get("Column") {
        return field_from_body("column", column, value, aliases, None);
    }
    if let Some(measure) = value.get("Measure") {
        return field_from_body("measure", measure, value, aliases, None);
    }
    if let Some(aggregation) = value.get("Aggregation") {
        let function = aggregation
            .get("Function")
            .and_then(Value::as_i64)
            .map(aggregation_name);
        let inner = aggregation.get("Expression")?;
        let mut field = field_from_any(inner, aliases)
            .or_else(|| field_from_body("column", inner, value, aliases, None))?;
        field["kind"] = json!("aggregation");
        field["aggregation"] = function.clone().map(Value::String).unwrap_or(Value::Null);
        if let Some(name) = value.get("Name").and_then(Value::as_str) {
            field["name"] = json!(name);
        }
        return Some(field);
    }
    if let Some(hierarchy) = value.get("Hierarchy") {
        let property = hierarchy
            .get("Hierarchy")
            .and_then(Value::as_str)
            .or_else(|| hierarchy.get("Property").and_then(Value::as_str))?;
        let source = find_source_ref(hierarchy);
        let entity = source.and_then(|source| aliases.get(source)).cloned();
        return Some(json!({
            "name": value.get("Name").cloned().unwrap_or(json!(property)),
            "kind": "hierarchy",
            "entity": entity,
            "property": property,
            "aggregation": null,
        }));
    }
    None
}

pub(crate) fn field_from_body(
    kind: &str,
    body: &Value,
    outer: &Value,
    aliases: &HashMap<String, String>,
    aggregation: Option<String>,
) -> Option<Value> {
    let property = body.get("Property").and_then(Value::as_str)?;
    let source = find_source_ref(body);
    let entity = source.and_then(|source| aliases.get(source)).cloned();
    let default_name = match &entity {
        Some(entity) => format!("{entity}.{property}"),
        None => property.to_string(),
    };
    Some(json!({
        "name": outer.get("Name").and_then(Value::as_str).unwrap_or(&default_name),
        "kind": kind,
        "entity": entity,
        "property": property,
        "aggregation": aggregation,
    }))
}

pub(crate) fn find_source_ref(value: &Value) -> Option<&str> {
    match value {
        Value::Object(map) => {
            if let Some(source_ref) = map.get("SourceRef").and_then(Value::as_object) {
                if let Some(source) = source_ref.get("Source").and_then(Value::as_str) {
                    return Some(source);
                }
            }
            for child in map.values() {
                if let Some(found) = find_source_ref(child) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(items) => items.iter().find_map(find_source_ref),
        _ => None,
    }
}

pub(crate) fn aggregation_name(function: i64) -> String {
    match function {
        0 => "sum",
        1 => "average",
        2 => "count",
        3 => "min",
        4 => "max",
        5 => "count_non_null",
        6 => "median",
        7 => "standard_deviation",
        8 => "variance",
        _ => "aggregate",
    }
    .to_string()
}

pub(crate) fn collect_filter_fields(
    value: &Value,
    aliases: &HashMap<String, String>,
    out: &mut Vec<Value>,
) {
    if let Some(column) = value.get("Column") {
        if let Some(field) = field_from_body("column", column, value, aliases, None) {
            out.push(field);
        }
    }
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                if key != "Column" {
                    collect_filter_fields(child, aliases, out);
                }
            }
        }
        Value::Array(items) => {
            for child in items {
                collect_filter_fields(child, aliases, out);
            }
        }
        _ => {}
    }
}

pub(crate) fn dedupe_fields(fields: &mut Vec<Value>) {
    let mut seen = HashSet::new();
    fields.retain(|field| {
        let key = field
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        seen.insert(key)
    });
}

pub(crate) fn projection_fields(config: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(projections) = config
        .pointer("/singleVisual/projections")
        .and_then(Value::as_object)
    {
        for (role, entries) in projections {
            if let Some(entries) = entries.as_array() {
                for entry in entries {
                    if let Some(query_ref) = entry.get("queryRef").and_then(Value::as_str) {
                        let mut field = parse_query_ref(query_ref);
                        field["role"] = json!(role);
                        out.push(field);
                    }
                }
            }
        }
    }
    out
}

pub(crate) fn parse_query_ref(query_ref: &str) -> Value {
    let mut aggregation = Value::Null;
    let mut inner = query_ref.trim();
    if let Some(open) = inner.find('(') {
        if inner.ends_with(')') {
            aggregation = json!(inner[..open].to_lowercase());
            inner = &inner[open + 1..inner.len() - 1];
        }
    }
    let mut parts = inner.rsplitn(2, '.');
    let property = parts.next().unwrap_or(inner).to_string();
    let entity = parts.next().map(str::to_string);
    json!({
        "name": query_ref,
        "query_ref": query_ref,
        "kind": if aggregation.is_null() { "column" } else { "aggregation" },
        "entity": entity,
        "property": property,
        "aggregation": aggregation,
    })
}

pub fn visual_fields(doc: &Value, page: Option<&str>, visual: &str) -> Result<Value, String> {
    let location = find_visual(doc, page, visual)?;
    let section = &sections(doc)?[location.page_index];
    let container = &section["visualContainers"][location.visual_index];
    visual_fields_for_container(section, container, visual)
}

pub(crate) fn visual_fields_for_container(
    section: &Value,
    container: &Value,
    visual: &str,
) -> Result<Value, String> {
    let config = visual_config(container)?;
    let mut projections = projection_fields(&config);
    let query_value = match container.get("query") {
        Some(Value::String(text)) => serde_json::from_str::<Value>(text).ok(),
        Some(value) => Some(value.clone()),
        None => None,
    };
    let (mut selects, mut filters) = query_value
        .as_ref()
        .map(parse_query_fields)
        .unwrap_or_else(|| (Vec::new(), Vec::new()));
    let aliases = query_value
        .as_ref()
        .and_then(find_semantic_query)
        .map(query_aliases)
        .unwrap_or_default();
    let mut visual_filter_fields = Vec::new();
    collect_filter_fields(
        &visual_filters(container)?,
        &aliases,
        &mut visual_filter_fields,
    );
    filters.extend(visual_filter_fields);
    dedupe_fields(&mut filters);
    // Enrich projection refs with measure/column details from the query.
    let by_name: HashMap<String, Value> = selects
        .iter()
        .filter_map(|field| {
            field
                .get("name")
                .and_then(Value::as_str)
                .map(|name| (name.to_string(), field.clone()))
        })
        .collect();
    for projection in &mut projections {
        if let Some(name) = projection.get("name").and_then(Value::as_str) {
            if let Some(detail) = by_name.get(name) {
                projection["kind"] = detail.get("kind").cloned().unwrap_or(json!("column"));
                projection["aggregation"] =
                    detail.get("aggregation").cloned().unwrap_or(Value::Null);
            }
        }
    }
    let mut merged = projections.clone();
    merged.extend(selects.clone());
    merged.extend(filters.clone());
    dedupe_fields(&mut merged);
    Ok(json!({
        "page": page_name(section)?,
        "visual": config.get("name").cloned().unwrap_or(json!(visual)),
        "visual_type": config.pointer("/singleVisual/visualType").cloned().unwrap_or(Value::Null),
        "count": merged.len(),
        "fields": merged,
        "projections": projections,
        "select": std::mem::take(&mut selects),
        "filters": filters,
    }))
}
