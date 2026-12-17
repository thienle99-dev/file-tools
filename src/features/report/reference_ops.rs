//! Field and measure reference replacement, plus batch operations.

use super::*;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub(crate) fn source_alias_entity(
    value: &Value,
    aliases: &HashMap<String, String>,
) -> Option<String> {
    find_source_ref(value).and_then(|alias| aliases.get(alias).cloned())
}

pub(crate) fn replace_source_aliases(value: &mut Value, source: &str, target: &str) {
    match value {
        Value::Object(map) => {
            if let Some(source_ref) = map.get_mut("SourceRef").and_then(Value::as_object_mut) {
                if source_ref.get("Source").and_then(Value::as_str) == Some(source) {
                    source_ref.insert("Source".into(), json!(target));
                }
            }
            for child in map.values_mut() {
                replace_source_aliases(child, source, target);
            }
        }
        Value::Array(items) => {
            for child in items {
                replace_source_aliases(child, source, target);
            }
        }
        _ => {}
    }
}

pub(crate) fn replace_field_nodes(
    value: &mut Value,
    aliases: &HashMap<String, String>,
    target_alias: &str,
    from: &FieldKey,
    to: &FieldKey,
    measures_only: bool,
) -> usize {
    let mut replaced = 0;
    if let Value::Object(map) = value {
        for kind in ["Column", "Measure"] {
            if measures_only && kind != "Measure" {
                continue;
            }
            if let Some(body) = map.get_mut(kind) {
                let property_matches =
                    body.get("Property").and_then(Value::as_str) == Some(&from.property);
                let entity_matches = from.entity.as_deref().is_none_or(|entity| {
                    source_alias_entity(body, aliases).as_deref() == Some(entity)
                });
                if property_matches && entity_matches {
                    if let Some(object) = body.as_object_mut() {
                        object.insert("Property".into(), json!(to.property));
                    }
                    if to.entity != from.entity {
                        if let Some(old_alias) = find_source_ref(body).map(str::to_string) {
                            replace_source_aliases(body, &old_alias, target_alias);
                        }
                    }
                    replaced += 1;
                }
            }
        }
    }
    match value {
        Value::Object(map) => {
            for child in map.values_mut() {
                replaced +=
                    replace_field_nodes(child, aliases, target_alias, from, to, measures_only);
            }
        }
        Value::Array(items) => {
            for child in items {
                replaced +=
                    replace_field_nodes(child, aliases, target_alias, from, to, measures_only);
            }
        }
        _ => {}
    }
    replaced
}

pub(crate) fn replace_query_references(value: &mut Value, from: &FieldKey, to: &FieldKey) -> usize {
    let mut count = 0;
    match value {
        Value::Object(map) => {
            for item in map.values_mut() {
                count += replace_query_references(item, from, to);
            }
        }
        Value::Array(items) => {
            for item in items {
                count += replace_query_references(item, from, to);
            }
        }
        Value::String(reference) => {
            if let Ok(parsed) = parse_field_key(reference) {
                if parsed.property == from.property
                    && parsed.entity == from.entity
                    && from.aggregation.as_deref().is_none_or(|aggregation| {
                        parsed.aggregation.as_deref() == Some(aggregation)
                    })
                {
                    let replacement = match (&parsed.aggregation, &to.entity) {
                        (Some(aggregation), Some(entity)) => {
                            format!(
                                "{}({entity}.{property})",
                                aggregation,
                                property = to.property
                            )
                        }
                        (Some(aggregation), None) => {
                            format!("{}({})", aggregation, to.property)
                        }
                        (None, Some(entity)) => format!("{entity}.{}", to.property),
                        (None, None) => to.property.clone(),
                    };
                    *reference = replacement;
                    count += 1;
                }
            }
        }
        _ => {}
    }
    count
}

pub(crate) fn replace_query_field_refs_scoped(
    query: &mut Value,
    from: &FieldKey,
    to: &FieldKey,
    measures_only: bool,
) -> usize {
    let mut aliases = HashMap::new();
    let mut query_nodes = Vec::new();
    collect_queries(query, &mut query_nodes);
    // Alias maps are scoped to a visual query. Power BI's legacy layout normally
    // contains one semantic query per visual; this map also handles nested shape commands.
    if let Some(from) = query_nodes.first() {
        aliases = query_aliases(from);
    }
    let mut target_alias = to.entity.as_ref().and_then(|entity| {
        aliases
            .iter()
            .find_map(|(alias, table)| (table == entity).then(|| alias.clone()))
    });
    let mut replace_count = 0;
    fn visit(
        value: &mut Value,
        from: &FieldKey,
        to: &FieldKey,
        target_alias: &mut Option<String>,
        replace_count: &mut usize,
        measures_only: bool,
    ) {
        if let Some(query) = find_semantic_query_mut(value) {
            let aliases = query_aliases(query);
            if let Some(entity) = &to.entity {
                let alias = target_alias.get_or_insert_with(|| {
                    if let Some(existing) = aliases
                        .iter()
                        .find_map(|(alias, table)| (table == entity).then(|| alias.clone()))
                    {
                        existing
                    } else {
                        let mut index = 0usize;
                        let alias = loop {
                            let candidate = format!("T{index}");
                            if !aliases.contains_key(&candidate) {
                                break candidate;
                            }
                            index += 1;
                        };
                        alias
                    }
                });
                if !aliases.values().any(|table| table == entity) {
                    if let Some(from) = query.get_mut("From").and_then(Value::as_array_mut) {
                        from.push(json!({"Name": alias, "Entity": entity}));
                    }
                }
            }
            let target_alias = target_alias.as_deref().unwrap_or("");
            *replace_count +=
                replace_field_nodes(query, &aliases, target_alias, from, to, measures_only);
        } else {
            match value {
                Value::Object(map) => {
                    for child in map.values_mut() {
                        visit(child, from, to, target_alias, replace_count, measures_only);
                    }
                }
                Value::Array(items) => {
                    for child in items {
                        visit(child, from, to, target_alias, replace_count, measures_only);
                    }
                }
                _ => {}
            }
        }
    }
    visit(
        query,
        from,
        to,
        &mut target_alias,
        &mut replace_count,
        measures_only,
    );
    replace_count + replace_query_references(query, from, to)
}

pub(crate) fn replace_field_references_inner(
    doc: &mut Value,
    from: &str,
    to: &str,
    page: Option<&str>,
    measures_only: bool,
) -> Result<Value, String> {
    let from_key = parse_field_key(from)?;
    let to_key = parse_field_key(to)?;
    if measures_only && from_key.aggregation.is_some() {
        return Err("invalid_measure: provide a measure name without aggregation wrapper".into());
    }
    if from_key.entity != to_key.entity && (from_key.entity.is_none() || to_key.entity.is_none()) {
        return Err("invalid_field_replacement: cross-table replacements require qualified source and target names".into());
    }
    if from_key.property == to_key.property && from_key.entity == to_key.entity {
        return Err("invalid_field_replacement: source and target are identical".into());
    }
    let indexes = match page {
        Some(page) => vec![find_page_index(doc, page)?],
        None => (0..sections(doc)?.len()).collect(),
    };
    let mut results = Vec::new();
    for page_index in indexes {
        let section_name = page_name(&sections(doc)?[page_index])?.to_string();
        let visual_count = sections(doc)?[page_index]
            .get("visualContainers")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        for visual_index in 0..visual_count {
            let section = &mut sections_mut(doc)?[page_index];
            let container = &mut section["visualContainers"][visual_index];
            let mut config = visual_config(container)?;
            let mut count = 0usize;
            let mut query = match container.get("query") {
                Some(_) => Some(query_as_value(container)?),
                None => None,
            };
            let measure_present = query.as_ref().is_some_and(|query| {
                parse_query_fields(query).0.iter().any(|field| {
                    field.get("kind").and_then(Value::as_str) == Some("measure")
                        && field_matches(field, &from_key)
                })
            });
            if !measures_only || measure_present {
                if let Some(projections) = config.pointer_mut("/singleVisual/projections") {
                    count += replace_query_references(projections, &from_key, &to_key);
                    store_visual_config(container)?;
                    config = visual_config(container)?;
                }
            }
            if let Some(query) = query.as_mut() {
                let refs =
                    replace_query_field_refs_scoped(query, &from_key, &to_key, measures_only);
                count += refs;
                if refs > 0 {
                    set_query_value(container, query)?;
                }
            }
            if let Some(query) = query.as_ref() {
                let aliases = find_semantic_query(query)
                    .map(query_aliases)
                    .unwrap_or_default();
                let target_alias = to_key
                    .entity
                    .as_ref()
                    .and_then(|entity| {
                        aliases
                            .iter()
                            .find_map(|(alias, table)| (table == entity).then_some(alias.as_str()))
                    })
                    .unwrap_or("");
                let mut filters = filters_of(container)?;
                let replacements = replace_field_nodes(
                    &mut filters,
                    &aliases,
                    target_alias,
                    &from_key,
                    &to_key,
                    measures_only,
                );
                if replacements > 0 {
                    store_filters(container, &filters)?;
                    count += replacements;
                }
            }
            if count > 0 {
                results.push(json!({
                    "page": section_name,
                    "visual": config.get("name").and_then(Value::as_str).unwrap_or(""),
                    "replacements": count,
                }));
            }
        }
    }
    let count = results
        .iter()
        .map(|entry| entry["replacements"].as_u64().unwrap_or(0))
        .sum::<u64>();
    Ok(
        json!({"from": from, "to": to, "count": count, "visuals_changed": results.len(), "changes": results}),
    )
}

pub fn replace_field_references(
    doc: &mut Value,
    from: &str,
    to: &str,
    page: Option<&str>,
) -> Result<Value, String> {
    replace_field_references_inner(doc, from, to, page, false)
}

pub fn replace_measure_references(
    doc: &mut Value,
    from: &str,
    to: &str,
    page: Option<&str>,
) -> Result<Value, String> {
    replace_field_references_inner(doc, from, to, page, true)
}

pub fn rename_visuals_batch(doc: &mut Value, renames: &[VisualRename]) -> Result<Value, String> {
    if renames.is_empty() {
        return Err("invalid_renames: provide at least one rename".into());
    }
    let mut targets = Vec::with_capacity(renames.len());
    let mut seen = HashSet::new();
    let mut destination_names = HashSet::new();
    let mut page_indexes = HashMap::<String, usize>::new();
    let mut visuals_by_page = HashMap::<usize, (usize, HashMap<String, Vec<usize>>)>::new();
    for rename in renames {
        let new_name = rename.new_name.trim();
        if new_name.is_empty() {
            return Err("invalid_visual_name: new_name cannot be empty".into());
        }
        let page_index = if let Some(index) = page_indexes.get(&rename.page) {
            *index
        } else {
            let index = find_page_index(doc, &rename.page)?;
            page_indexes.insert(rename.page.clone(), index);
            index
        };
        if let std::collections::hash_map::Entry::Vacant(entry) = visuals_by_page.entry(page_index)
        {
            let section = &sections(doc)?[page_index];
            let containers = section
                .get("visualContainers")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            if containers.len() > MAX_VISUALS_PER_PAGE {
                return Err(format!(
                    "too_many_visuals: page has more than {MAX_VISUALS_PER_PAGE}"
                ));
            }
            let mut names = HashMap::<String, Vec<usize>>::new();
            for (index, container) in containers.iter().enumerate() {
                if let Some(name) = visual_name(container) {
                    names.entry(name).or_default().push(index);
                }
            }
            entry.insert((containers.len(), names));
        }
        let (visual_count, names) = &visuals_by_page[&page_index];
        let visual_index = match rename.visual.parse::<usize>() {
            Ok(index) if index < *visual_count => index,
            _ => {
                let hits = names.get(&rename.visual).ok_or_else(|| {
                    format!("visual_not_found: no visual named '{}'", rename.visual)
                })?;
                if hits.len() > 1 {
                    return Err(format!(
                        "ambiguous_visual: '{}' appears on {} pages; pass page",
                        rename.visual,
                        hits.len()
                    ));
                }
                hits[0]
            }
        };
        let key = (page_index, visual_index);
        if !seen.insert(key) {
            return Err("duplicate_visual_rename: a visual appears more than once".into());
        }
        if !destination_names.insert((page_index, new_name.to_string())) {
            return Err(format!(
                "duplicate_visual_name: multiple visuals would be named '{new_name}' on page '{}'",
                rename.page
            ));
        }
        targets.push((
            key,
            rename.page.clone(),
            rename.visual.clone(),
            new_name.to_string(),
        ));
    }
    let mut names_after_renames = HashMap::<usize, HashSet<String>>::new();
    for (location, page, _, new_name) in &targets {
        if let std::collections::hash_map::Entry::Vacant(entry) =
            names_after_renames.entry(location.0)
        {
            let section = &sections(doc)?[location.0];
            let mut names = HashSet::new();
            if let Some(containers) = section.get("visualContainers").and_then(Value::as_array) {
                for (index, container) in containers.iter().enumerate() {
                    if !seen.contains(&(location.0, index)) {
                        if let Some(name) = visual_name(container) {
                            names.insert(name);
                        }
                    }
                }
            }
            entry.insert(names);
        }
        if names_after_renames[&location.0].contains(new_name) {
            return Err(format!(
                "duplicate_visual_name: '{new_name}' already exists on page '{page}'"
            ));
        }
    }
    let mut results = Vec::new();
    for (location, page, old_name, new_name) in targets {
        let section = &mut sections_mut(doc)?[location.0];
        let container = &mut section["visualContainers"][location.1];
        let config = ensure_visual_config(container)?;
        let previous = config.insert("name".into(), json!(new_name));
        store_visual_config(container)?;
        results.push(json!({"page": page, "previous_name": previous, "name": new_name, "selected_as": old_name}));
    }
    Ok(json!({"count": results.len(), "renamed": results}))
}

pub(crate) fn replace_batch_operation(doc: &mut Value, operation: &Value) -> Result<Value, String> {
    let name = operation
        .get("operation")
        .and_then(Value::as_str)
        .ok_or("invalid_batch_operation: operation name is required")?;
    let args = operation
        .get("arguments")
        .filter(|value| value.is_object())
        .ok_or("invalid_batch_operation: arguments must be an object")?;
    match name {
        "replace_field_references" => {
            let p: ReplaceFieldReferencesBatchArgs = serde_json::from_value(args.clone())
                .map_err(|error| format!("invalid_batch_operation: {error}"))?;
            replace_field_references(doc, &p.from_field, &p.to_field, p.page.as_deref())
        }
        "replace_measure_references" => {
            let p: ReplaceMeasureReferencesBatchArgs = serde_json::from_value(args.clone())
                .map_err(|error| format!("invalid_batch_operation: {error}"))?;
            replace_measure_references(doc, &p.from_measure, &p.to_measure, p.page.as_deref())
        }
        "rename_visuals_batch" => {
            let p: RenameVisualsBatchArgs = serde_json::from_value(args.clone())
                .map_err(|error| format!("invalid_batch_operation: {error}"))?;
            rename_visuals_batch(doc, &p.renames)
        }
        _ => Err(format!(
            "unsupported_batch_operation: '{name}' is not allowed"
        )),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct ReplaceFieldReferencesBatchArgs {
    pub(crate) from_field: String,
    pub(crate) to_field: String,
    pub(crate) page: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ReplaceMeasureReferencesBatchArgs {
    pub(crate) from_measure: String,
    pub(crate) to_measure: String,
    pub(crate) page: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct RenameVisualsBatchArgs {
    pub(crate) renames: Vec<VisualRename>,
}

pub fn batch_report_operations(doc: &mut Value, operations: &[Value]) -> Result<Value, String> {
    if operations.is_empty() {
        return Err("invalid_batch: provide at least one operation".into());
    }
    let mut results = Vec::with_capacity(operations.len());
    let mut working = doc.clone();
    for (index, operation) in operations.iter().enumerate() {
        let result = replace_batch_operation(&mut working, operation)
            .map_err(|error| format!("batch_operation_failed: index {index}: {error}"))?;
        results.push(result);
    }
    *doc = working;
    Ok(json!({"operation_count": results.len(), "results": results, "atomic": true}))
}
