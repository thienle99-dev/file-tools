//! Dependency, field-reference and duplicate analysis.

use super::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

pub fn dependencies(doc: &Value) -> Result<Value, String> {
    let list = sections(doc)?;
    let mut pages = Vec::new();
    let mut field_usage: BTreeMap<String, (Value, HashSet<String>, usize)> = BTreeMap::new();
    let mut visual_count = 0usize;
    for section in list {
        let name = page_name(section).unwrap_or("");
        let display = page_display_name(section);
        let containers = section.get("visualContainers").and_then(Value::as_array);
        let page_visual_count = containers.map_or(0, Vec::len);
        visual_count += page_visual_count;
        pages.push(json!({
            "name": name,
            "display_name": display,
            "visual_count": page_visual_count,
        }));
        for container in containers.into_iter().flatten() {
            let config = match visual_config(container) {
                Ok(config) => config,
                Err(_) => continue,
            };
            let mut fields = projection_fields(&config);
            let (selects, filters) = match container.get("query") {
                Some(Value::String(text)) => serde_json::from_str::<Value>(text)
                    .map(|query| parse_query_fields(&query))
                    .unwrap_or_else(|_| (Vec::new(), Vec::new())),
                Some(value) => parse_query_fields(value),
                None => (Vec::new(), Vec::new()),
            };
            fields.extend(selects);
            fields.extend(filters);
            dedupe_fields(&mut fields);
            for field in fields {
                let key = field
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if key.is_empty() {
                    continue;
                }
                let entry = field_usage
                    .entry(key)
                    .or_insert_with(|| (field.clone(), HashSet::new(), 0));
                entry.1.insert(display.clone());
                entry.2 += 1;
            }
        }
    }
    let field_usage: Vec<Value> = field_usage
        .into_values()
        .map(|(field, pages, count)| {
            json!({
                "field": field.get("name").cloned().unwrap_or(Value::Null),
                "kind": field.get("kind").cloned().unwrap_or(Value::Null),
                "entity": field.get("entity").cloned().unwrap_or(Value::Null),
                "property": field.get("property").cloned().unwrap_or(Value::Null),
                "aggregation": field.get("aggregation").cloned().unwrap_or(Value::Null),
                "used_by_visuals": count,
                "pages": pages.into_iter().collect::<Vec<_>>(),
            })
        })
        .collect();
    let bookmarks = bookmarks(doc)?;
    Ok(json!({
        "summary": {
            "pages": list.len(),
            "visuals": visual_count,
            "fields": field_usage.len(),
            "bookmarks": bookmarks.get("count").cloned().unwrap_or(json!(0)),
        },
        "pages": pages,
        "field_usage": field_usage,
        "bookmarks": bookmarks.get("bookmarks").cloned().unwrap_or(json!([])),
    }))
}

#[derive(Clone)]
pub(crate) struct FieldKey {
    pub(crate) entity: Option<String>,
    pub(crate) property: String,
    pub(crate) aggregation: Option<String>,
}

pub(crate) fn parse_field_key(value: &str) -> Result<FieldKey, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("invalid_field: field reference cannot be empty".into());
    }
    let (aggregation, inner) = if let Some(open) = value.find('(') {
        if !value.ends_with(')') {
            return Err("invalid_field: malformed aggregation reference".into());
        }
        (
            Some(value[..open].trim().to_ascii_lowercase()),
            &value[open + 1..value.len() - 1],
        )
    } else {
        (None, value)
    };
    let (entity, property) = match inner.rsplit_once('.') {
        Some((entity, property)) if !entity.is_empty() && !property.is_empty() => {
            (Some(entity.to_string()), property.to_string())
        }
        _ => (None, inner.to_string()),
    };
    if property.is_empty() {
        return Err("invalid_field: field property cannot be empty".into());
    }
    Ok(FieldKey {
        entity,
        property,
        aggregation,
    })
}

pub(crate) fn field_matches(field: &Value, key: &FieldKey) -> bool {
    let property_matches = field.get("property").and_then(Value::as_str) == Some(&key.property);
    let entity_matches = key
        .entity
        .as_deref()
        .is_none_or(|entity| field.get("entity").and_then(Value::as_str) == Some(entity));
    let aggregation_matches = key.aggregation.as_deref().is_none_or(|aggregation| {
        field
            .get("aggregation")
            .and_then(Value::as_str)
            .is_some_and(|actual| actual.eq_ignore_ascii_case(aggregation))
    });
    property_matches && entity_matches && aggregation_matches
}

pub fn find_field_references(
    doc: &Value,
    field: &str,
    page: Option<&str>,
) -> Result<Value, String> {
    let key = parse_field_key(field)?;
    let list = sections(doc)?;
    let page_indexes = match page {
        Some(page) => vec![find_page_index(doc, page)?],
        None => (0..list.len()).collect(),
    };
    let mut references = Vec::new();
    for page_index in page_indexes {
        let section = &list[page_index];
        let Some(containers) = section.get("visualContainers").and_then(Value::as_array) else {
            continue;
        };
        for container in containers {
            let Some(name) = visual_name(container) else {
                continue;
            };
            let fields = visual_fields_for_container(section, container, &name)?;
            for matched in fields["fields"].as_array().into_iter().flatten() {
                if field_matches(matched, &key) {
                    references.push(json!({
                        "page": page_name(section)?,
                        "visual": name,
                        "field": matched,
                    }));
                }
            }
        }
    }
    Ok(json!({"field": field, "count": references.len(), "references": references}))
}

pub fn find_duplicate_visuals(doc: &Value, page: Option<&str>) -> Result<Value, String> {
    let indexes = match page {
        Some(page) => vec![find_page_index(doc, page)?],
        None => (0..sections(doc)?.len()).collect(),
    };
    let mut groups: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for page_index in indexes {
        let section = &sections(doc)?[page_index];
        let Some(containers) = section.get("visualContainers").and_then(Value::as_array) else {
            continue;
        };
        if containers.len() > MAX_VISUALS_PER_PAGE {
            return Err(format!(
                "too_many_visuals: page has more than {MAX_VISUALS_PER_PAGE}"
            ));
        }
        for container in containers {
            let Ok(config) = visual_config(container) else {
                continue;
            };
            let query = query_as_value(container)
                .unwrap_or_else(|_| container.get("query").cloned().unwrap_or(Value::Null));
            let key = json!({
                "type": config.pointer("/singleVisual/visualType").cloned().unwrap_or(Value::Null),
                "projections": config.pointer("/singleVisual/projections").cloned().unwrap_or(json!({})),
                "query": query,
                "filters": visual_filters(container).unwrap_or(Value::Null),
            }).to_string();
            groups.entry(key).or_default().push(json!({
                "page": page_name(section)?,
                "visual": config.get("name").cloned().unwrap_or(Value::Null),
                "type": config.pointer("/singleVisual/visualType").cloned().unwrap_or(Value::Null),
            }));
        }
    }
    let duplicates: Vec<Vec<Value>> = groups
        .into_values()
        .filter(|group| group.len() > 1)
        .collect();
    Ok(json!({"count": duplicates.len(), "duplicate_groups": duplicates}))
}

pub(crate) fn model_fields(
    model_schema: &Value,
) -> Result<HashMap<String, HashMap<String, u8>>, String> {
    let tables = model_schema
        .get("tables")
        .ok_or("invalid_model_schema: expected a tables property")?;
    let mut output = HashMap::new();
    match tables {
        Value::Array(tables) => {
            for table in tables {
                let name = table
                    .get("name")
                    .or_else(|| table.get("Name"))
                    .and_then(Value::as_str)
                    .ok_or("invalid_model_schema: every table needs a name")?;
                let mut fields = HashMap::<String, u8>::new();
                for (key, kind) in [("columns", "column"), ("measures", "measure")] {
                    if let Some(items) = table.get(key).and_then(Value::as_array) {
                        for item in items {
                            let field = item.as_str().or_else(|| item.get("name").and_then(Value::as_str))
                                .ok_or("invalid_model_schema: fields must be strings or objects with name")?;
                            *fields.entry(field.to_string()).or_default() |=
                                if kind == "column" { 1 } else { 2 };
                        }
                    }
                }
                output.insert(name.to_string(), fields);
            }
        }
        Value::Object(tables) => {
            for (name, table) in tables {
                let mut fields = HashMap::<String, u8>::new();
                for (key, kind) in [("columns", "column"), ("measures", "measure")] {
                    if let Some(items) = table.get(key).and_then(Value::as_array) {
                        for item in items {
                            let field = item.as_str().or_else(|| item.get("name").and_then(Value::as_str))
                                .ok_or("invalid_model_schema: fields must be strings or objects with name")?;
                            *fields.entry(field.to_string()).or_default() |=
                                if kind == "column" { 1 } else { 2 };
                        }
                    }
                }
                output.insert(name.clone(), fields);
            }
        }
        _ => return Err("invalid_model_schema: tables must be an array or object".into()),
    }
    Ok(output)
}

pub fn find_broken_references(doc: &Value, model_schema: &Value) -> Result<Value, String> {
    let schema = model_fields(model_schema)?;
    let mut broken = Vec::new();
    let pages = sections(doc)?;
    for section in pages {
        let Some(containers) = section.get("visualContainers").and_then(Value::as_array) else {
            continue;
        };
        let page = page_name(section)?;
        let mut name_counts = HashMap::<String, usize>::new();
        for name in containers.iter().filter_map(visual_name) {
            *name_counts.entry(name).or_default() += 1;
        }
        if !name_counts.is_empty() && pages.len() > MAX_PAGES {
            return Err(format!("too_many_pages: layout has more than {MAX_PAGES}"));
        }
        if !name_counts.is_empty() && containers.len() > MAX_VISUALS_PER_PAGE {
            return Err(format!(
                "too_many_visuals: page has more than {MAX_VISUALS_PER_PAGE}"
            ));
        }
        for container in containers {
            let Some(name) = visual_name(container) else {
                continue;
            };
            // `find_visual` treats a numeric identifier as the visual's array
            // index on an explicit page. Preserve that precedence while
            // avoiding a full page scan for ordinary names.
            let indexed_container = name
                .parse::<usize>()
                .ok()
                .filter(|index| *index < containers.len())
                .map(|index| &containers[index]);
            let field_container = if let Some(indexed) = indexed_container {
                indexed
            } else {
                if let Some(count) = name_counts.get(&name).filter(|count| **count > 1) {
                    return Err(format!(
                        "ambiguous_visual: '{}' appears on {} pages; pass page",
                        name, count
                    ));
                }
                container
            };
            let fields = visual_fields_for_container(section, field_container, &name)?;
            for field in fields["fields"].as_array().into_iter().flatten() {
                let (Some(entity), Some(property)) =
                    (field["entity"].as_str(), field["property"].as_str())
                else {
                    continue;
                };
                let kind = field["kind"].as_str().unwrap_or("column");
                let expected_kind = if kind == "measure" { 2 } else { 3 };
                let exists = schema.get(entity).is_some_and(|fields| {
                    fields
                        .get(property)
                        .is_some_and(|available_kinds| available_kinds & expected_kind != 0)
                });
                if !exists {
                    broken.push(json!({"page": page, "visual": name, "field": field}));
                }
            }
        }
    }
    Ok(json!({"count": broken.len(), "broken_references": broken}))
}

pub fn find_orphan_resources(doc: &Value, resources: &[String]) -> Result<Value, String> {
    let serialized = serde_json::to_string(doc)
        .map_err(|error| format!("invalid_layout: {error}"))?
        .to_ascii_lowercase();
    let mut resource_candidates = Vec::new();
    let mut patterns = Vec::new();
    for resource in resources {
        let lower = resource.to_ascii_lowercase();
        if !lower.contains("staticresources/") {
            continue;
        }
        let file = lower.rsplit('/').next().unwrap_or(&lower).to_string();
        let stem = file
            .rsplit_once('.')
            .map(|(stem, _)| stem)
            .unwrap_or(&file)
            .to_string();
        patterns.push(regex::escape(&file));
        patterns.push(regex::escape(&stem));
        resource_candidates.push((resource, file, stem));
    }
    let matcher = regex::RegexSet::new(&patterns).ok();
    let matched_patterns = matcher.as_ref().map(|set| set.matches(&serialized));
    let mut orphan_candidates = Vec::new();
    for (index, (resource, file, stem)) in resource_candidates.iter().enumerate() {
        let is_referenced = if let Some(matches) = &matched_patterns {
            matches.matched(index * 2) || matches.matched(index * 2 + 1)
        } else {
            serialized.contains(file) || serialized.contains(stem)
        };
        if !is_referenced {
            orphan_candidates.push(json!({"resource": resource, "confidence": "candidate", "reason": "resource path/name was not found in Report/Layout"}));
        }
    }
    Ok(
        json!({"count": orphan_candidates.len(), "candidate_orphans": orphan_candidates, "scope": "Report/Layout references only"}),
    )
}

pub fn get_visual_dependencies(doc: &Value, page: &str, visual: &str) -> Result<Value, String> {
    let location = find_visual(doc, Some(page), visual)?;
    let section = &sections(doc)?[location.page_index];
    let container = &section["visualContainers"][location.visual_index];
    let fields = visual_fields_for_container(section, container, visual)?;
    let canonical_name = fields["visual"].as_str().unwrap_or(visual);
    let config = section_config(section)?;
    let interactions = page_interactions(&config)?
        .iter()
        .filter(|entry| {
            entry.get("source").and_then(Value::as_str) == Some(canonical_name)
                || entry.get("target").and_then(Value::as_str) == Some(canonical_name)
        })
        .cloned()
        .collect::<Vec<_>>();
    let filters = visual_filters(container)?;
    Ok(
        json!({"page": fields["page"], "visual": fields["visual"], "fields": fields["fields"], "filters": filters, "interactions": interactions}),
    )
}

pub(crate) fn page_interactions(config: &Value) -> Result<&[Value], String> {
    match config.get("visualInteractions") {
        Some(Value::Array(interactions)) => Ok(interactions),
        Some(_) => Err(
            "invalid_visual_interactions: page config visualInteractions must be an array".into(),
        ),
        None => Ok(&[]),
    }
}

pub fn get_page_dependencies(doc: &Value, page: &str) -> Result<Value, String> {
    let index = find_page_index(doc, page)?;
    let section = &sections(doc)?[index];
    let visuals = section
        .get("visualContainers")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut interactions_by_visual = HashMap::<String, Vec<Value>>::new();
    let config = section_config(section)?;
    let interactions = page_interactions(&config)?;
    for interaction in interactions {
        let source = interaction.get("source").and_then(Value::as_str);
        let target = interaction.get("target").and_then(Value::as_str);
        if let Some(source) = source {
            interactions_by_visual
                .entry(source.to_string())
                .or_default()
                .push(interaction.clone());
        }
        if let Some(target) = target.filter(|target| Some(*target) != source) {
            interactions_by_visual
                .entry(target.to_string())
                .or_default()
                .push(interaction.clone());
        }
    }
    let mut fields = BTreeMap::<String, Value>::new();
    let mut visual_dependencies = Vec::new();
    for container in visuals {
        let Some(name) = visual_name(container) else {
            continue;
        };
        let field_details = visual_fields_for_container(section, container, &name)?;
        let dependencies = json!({
            "page": field_details["page"],
            "visual": field_details["visual"],
            "fields": field_details["fields"],
            "filters": visual_filters(container)?,
            "interactions": interactions_by_visual.get(&name).cloned().unwrap_or_default(),
        });
        for field in dependencies["fields"].as_array().into_iter().flatten() {
            let key = field["name"].as_str().unwrap_or("").to_string();
            if !key.is_empty() {
                fields.entry(key).or_insert_with(|| field.clone());
            }
        }
        visual_dependencies.push(dependencies);
    }
    let bookmarks = bookmark_names_for_section(doc, page_name(section)?);
    Ok(json!({
        "page": page_name(section)?,
        "visual_count": visuals.len(),
        "visuals": visual_dependencies,
        "fields": fields.into_values().collect::<Vec<_>>(),
        "filters": page_filters(section)?,
        "bookmarks": bookmarks,
    }))
}
