//! Report layout unit tests.

use super::*;
use serde_json::{json, Value};

fn visual1_config_json() -> String {
    serde_json::to_string(&json!({
            "name": "visual1",
            "layouts": [{"position": {"x": 10.0, "y": 20.0, "z": 1, "width": 400.0, "height": 300.0}}],
            "singleVisual": {
                "visualType": "barChart",
                "projections": {"Values": [{"queryRef": "Sum(Sales.Amount)"}]},
                "vcObjects": {"title": [{"properties": {"text": {"expr": {"Literal": {"Value": "'Revenue'"}}}}}]}
            }
        }))
        .unwrap()
}

fn visual1_query_json() -> String {
    serde_json::to_string(&json!({
            "Commands": [{"SemanticQueryDataShapeCommand": {"Query": {
                "Version": 2,
                "From": [{"Name": "s", "Entity": "Sales"}],
                "Select": [{"Aggregation": {"Expression": {"Column": {"Expression": {"SourceRef": {"Source": "s"}}, "Property": "Amount"}}, "Function": 0}, "Name": "Sum(Sales.Amount)"}],
                "Where": [{"Condition": {"In": {"Expressions": [{"Column": {"Expression": {"SourceRef": {"Source": "s"}}, "Property": "Country"}}], "Values": [["Germany"]]}}}]
            }}}]
        }))
        .unwrap()
}

fn visual2_config_json() -> String {
    serde_json::to_string(&json!({
            "name": "visual2",
            "layouts": [{"position": {"x": 500.0, "y": 20.0, "z": 2, "width": 300.0, "height": 200.0}}],
            "singleVisual": {"visualType": "card", "projections": {"Values": [{"queryRef": "Sum(Sales.Quantity)"}]}}
        }))
        .unwrap()
}

fn visual2_query_json() -> String {
    serde_json::to_string(&json!({
            "Commands": [{"SemanticQueryDataShapeCommand": {"Query": {
                "Version": 2,
                "From": [{"Name": "s", "Entity": "Sales"}],
                "Select": [{"Aggregation": {"Expression": {"Column": {"Expression": {"SourceRef": {"Source": "s"}}, "Property": "Quantity"}}, "Function": 0}, "Name": "Sum(Sales.Quantity)"}]
            }}}]
        }))
        .unwrap()
}

fn report_config_json() -> String {
    serde_json::to_string(&json!({
        "version": "3.18",
        "themeCollection": {
            "baseTheme": {"name": "CY17SU12", "version": "3.18", "type": 2},
            "customTheme": {"name": "Electric", "version": "3.18", "type": 2}
        },
        "activeSectionIndex": 0,
        "bookmarks": [
            {
                "name": "BookmarkGroup",
                "displayName": "Group",
                "children": [{
                    "name": "Bookmark1",
                    "displayName": "Overview home",
                    "explorationState": {
                        "version": "1.0",
                        "activeSection": "ReportSection1",
                        "sections": {
                            "ReportSection1": {
                                "visualContainers": {
                                    "visual2": {"singleVisual": {"display": {"mode": "hidden"}}}
                                }
                            }
                        }
                    }
                }]
            }
        ]
    }))
    .unwrap()
}

fn layout() -> Value {
    json!({
        "id": 0,
        "theme": "Electric",
        "filters": "[]",
        "sections": [
            {
                "name": "ReportSection1",
                "displayName": "Overview",
                "ordinal": 0,
                "width": 1280,
                "height": 720,
                "filters": "[]",
                "visualContainers": [
                    {
                        "x": 10.0, "y": 20.0, "z": 1, "width": 400.0, "height": 300.0,
                        "config": visual1_config_json(),
                        "query": visual1_query_json(),
                        "filters": "[]"
                    },
                    {
                        "x": 500.0, "y": 20.0, "z": 2, "width": 300.0, "height": 200.0,
                        "config": visual2_config_json(),
                        "query": visual2_query_json(),
                        "filters": "[]"
                    }
                ],
                "config": "{\"background\":[]}"
            },
            {
                "name": "ReportSection2",
                "displayName": "Details",
                "ordinal": 1,
                "width": 1280,
                "height": 720,
                "isHidden": false,
                "filters": "[{\"name\":\"PageFilter\"}]",
                "visualContainers": [],
                "config": "{}"
            }
        ],
        "config": report_config_json()
    })
}

#[test]
fn lists_pages_and_visuals() {
    let doc = layout();
    let pages = list_pages(&doc).unwrap();
    assert_eq!(pages["count"], 2);
    assert_eq!(pages["pages"][0]["name"], "ReportSection1");
    assert_eq!(pages["pages"][0]["visual_count"], 2);
    assert_eq!(pages["pages"][1]["filter_count"], 1);

    let overview = get_page(&doc, "Overview").unwrap();
    assert_eq!(overview["visuals"][0]["type"], "barChart");
    assert_eq!(overview["visuals"][0]["title"], "Revenue");

    let visuals = list_visuals(&doc, None).unwrap();
    assert_eq!(visuals["count"], 2);
    assert_eq!(visuals["visuals"][0]["name"], "visual1");
}

#[test]
fn renames_reorders_duplicates_and_deletes_pages() {
    let mut doc = layout();
    rename_page(&mut doc, "ReportSection1", "Home").unwrap();
    assert_eq!(
        list_pages(&doc).unwrap()["pages"][0]["display_name"],
        "Home"
    );

    reorder_pages(
        &mut doc,
        &["Details".to_string(), "ReportSection1".to_string()],
    )
    .unwrap();
    let pages = list_pages(&doc).unwrap();
    assert_eq!(pages["pages"][0]["display_name"], "Details");
    assert_eq!(pages["pages"][0]["ordinal"], 0);
    assert_eq!(pages["pages"][1]["display_name"], "Home");

    let duplicated = duplicate_page(&mut doc, "Home", None).unwrap();
    assert_eq!(duplicated["display_name"], "Home (copy)");
    assert_eq!(duplicated["index"], 2);
    assert_eq!(sections(&doc).unwrap()[2]["displayName"], "Home (copy)");
    assert_ne!(sections(&doc).unwrap()[2]["name"], "ReportSection1");

    let deleted = delete_page(&mut doc, "Home (copy)").unwrap();
    assert_eq!(deleted["remaining_pages"], 2);
    assert_eq!(sections(&doc).unwrap().len(), 2);
}

#[test]
fn moves_resizes_titles_and_merges_properties() {
    let mut doc = layout();
    let moved = set_position(&mut doc, None, "visual1", 15.5, 25.5).unwrap();
    assert_eq!(moved["position"]["x"], 15.5);
    assert_eq!(moved["position"]["y"], 25.5);
    let config = visual_config(&sections(&doc).unwrap()[0]["visualContainers"][0]).unwrap();
    assert_eq!(config["layouts"][0]["position"]["x"], 15.5);

    resize(&mut doc, Some("Overview"), "visual1", 500.0, 350.0).unwrap();
    let position = get_position(&doc, Some("Overview"), "visual1").unwrap();
    assert_eq!(position["position"]["width"], 500.0);
    assert_eq!(position["config_position"]["height"], 350.0);

    update_title(&mut doc, None, "visual1", "Revenue O'Brien", None).unwrap();
    let info = get_visual(&doc, None, "visual1").unwrap();
    assert_eq!(info["title"], "Revenue O'Brien");
    let raw = info["config"]["singleVisual"]["vcObjects"]["title"][0]["properties"]["text"]["expr"]
        ["Literal"]["Value"]
        .as_str()
        .unwrap();
    assert_eq!(raw, "'Revenue O''Brien'");

    update_properties(
            &mut doc,
            None,
            "visual1",
            &json!({"objects": {"labels": [{"properties": {"show": {"expr": {"Literal": {"Value": "true"}}}}}]}}),
            Some("/singleVisual"),
        )
        .unwrap();
    let info = get_visual(&doc, None, "visual1").unwrap();
    assert!(info["config"]["singleVisual"]["objects"]["labels"].is_array());
    assert!(update_properties(&mut doc, None, "visual1", &json!({"x": 1}), Some("/name")).is_err());
}

#[test]
fn creates_deletes_duplicates_and_copies_visuals() {
    let mut doc = layout();
    let template = sections(&doc).unwrap()[0]["visualContainers"][0].clone();

    let created = create_visual(
        &mut doc,
        "Details",
        &template,
        Some("details_visual"),
        Some(12.0),
        Some(18.0),
    )
    .unwrap();
    assert_eq!(created["name"], "details_visual");
    assert_eq!(created["position"]["x"], 12.0);
    assert_eq!(
        sections(&doc).unwrap()[1]["visualContainers"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let duplicated = duplicate_visual(
        &mut doc,
        Some("Overview"),
        "visual1",
        Some("visual1_copy"),
        15.0,
        25.0,
    )
    .unwrap();
    assert_eq!(duplicated["name"], "visual1_copy");
    assert_eq!(duplicated["position"]["x"], 25.0);
    assert_eq!(duplicated["position"]["y"], 45.0);

    let copied = copy_visual_to_page(
        &mut doc,
        Some("Overview"),
        "visual2",
        "Details",
        Some("visual2_details"),
        5.0,
        6.0,
    )
    .unwrap();
    assert_eq!(copied["target_page"], "ReportSection2");
    assert_eq!(copied["name"], "visual2_details");

    let deleted = delete_visual(&mut doc, Some("Overview"), "visual1_copy").unwrap();
    assert_eq!(deleted["name"], "visual1_copy");
    assert!(get_visual(&doc, Some("Overview"), "visual1_copy").is_err());
}

#[test]
fn changes_visual_type_fields_sort_visibility_and_z_order() {
    let mut doc = layout();
    let changed = change_visual_type(&mut doc, None, "visual1", "lineChart").unwrap();
    assert_eq!(changed["previous_type"], "barChart");
    assert_eq!(
        get_visual(&doc, None, "visual1").unwrap()["type"],
        "lineChart"
    );

    let projections = json!({"Values": [{"queryRef": "Sum(Sales.Quantity)"}]});
    let query = json!({"Commands": [{"SemanticQueryDataShapeCommand": {"Query": {
        "Version": 2,
        "From": [{"Name": "s", "Entity": "Sales"}],
        "Select": [{"Name": "Sum(Sales.Quantity)"}]
    }}}]});
    set_visual_fields(&mut doc, None, "visual1", &projections, &query).unwrap();
    let info = get_visual(&doc, None, "visual1").unwrap();
    assert_eq!(info["projections"], projections);
    assert_eq!(
        info["query"]["Commands"][0]["SemanticQueryDataShapeCommand"]["Query"]["Select"][0]["Name"],
        "Sum(Sales.Quantity)"
    );

    let order_by = json!([{"Direction": 1, "Expression": {"Column": {"Property": "Quantity"}}}]);
    set_visual_sort(&mut doc, None, "visual1", &order_by).unwrap();
    let sorted = get_visual(&doc, None, "visual1").unwrap();
    assert_eq!(
        sorted["query"]["Commands"][0]["SemanticQueryDataShapeCommand"]["Query"]["OrderBy"],
        order_by
    );

    set_visual_visibility(&mut doc, None, "visual1", false).unwrap();
    assert_eq!(get_visual(&doc, None, "visual1").unwrap()["visible"], false);
    let visual = &sections(&doc).unwrap()[0]["visualContainers"][0];
    assert_eq!(visual["isHidden"], true);

    set_visual_z_order(&mut doc, None, "visual1", 12).unwrap();
    let position = get_position(&doc, None, "visual1").unwrap();
    assert_eq!(position["position"]["z"], 12);
    assert_eq!(position["config_position"]["z"], 12);
}

#[test]
fn groups_and_locks_only_when_layout_schema_has_fields() {
    let mut doc = layout();
    let names = vec!["visual1".into(), "visual2".into()];
    assert!(group_visuals(&mut doc, "Overview", &names, None)
        .unwrap_err()
        .starts_with("unsupported_visual_grouping:"));
    assert!(lock_visuals(&mut doc, "Overview", &names, true)
        .unwrap_err()
        .starts_with("unsupported_visual_lock:"));

    for container in sections_mut(&mut doc).unwrap()[0]["visualContainers"]
        .as_array_mut()
        .unwrap()
    {
        container["groupId"] = Value::Null;
        container["isLocked"] = json!(false);
    }
    let grouped = group_visuals(&mut doc, "Overview", &names, Some("group-1")).unwrap();
    assert_eq!(grouped["group_id"], "group-1");
    assert_eq!(
        sections(&doc).unwrap()[0]["visualContainers"][0]["groupId"],
        "group-1"
    );
    assert_eq!(
        lock_visuals(&mut doc, "Overview", &names, true).unwrap()["locked"],
        true
    );
    assert_eq!(
        sections(&doc).unwrap()[0]["visualContainers"][1]["isLocked"],
        true
    );
    assert_eq!(
        ungroup_visuals(&mut doc, "Overview", &names).unwrap()["ungrouped"],
        true
    );
    assert!(sections(&doc).unwrap()[0]["visualContainers"][0]
        .get("groupId")
        .is_none());
}

#[test]
fn reads_and_updates_filters_at_each_scope() {
    let mut doc = layout();
    let report = filters(
        &doc,
        &GetReportFiltersParams {
            session_id: "s".into(),
            scope: None,
            page: None,
            visual: None,
        },
    )
    .unwrap();
    assert_eq!(report["count"], 0);

    let page = filters(
        &doc,
        &GetReportFiltersParams {
            session_id: "s".into(),
            scope: Some("page".into()),
            page: Some("Details".into()),
            visual: None,
        },
    )
    .unwrap();
    assert_eq!(page["count"], 1);

    update_filters(
        &mut doc,
        &UpdateReportFiltersParams {
            session_id: "s".into(),
            scope: "page".into(),
            filters: json!([{"name": "New"}]),
            page: Some("Overview".into()),
            visual: None,
            dry_run: None,
        },
    )
    .unwrap();
    let page = filters(
        &doc,
        &GetReportFiltersParams {
            session_id: "s".into(),
            scope: Some("page".into()),
            page: Some("Overview".into()),
            visual: None,
        },
    )
    .unwrap();
    assert_eq!(page["count"], 1);
    assert_eq!(page["filters"][0]["name"], "New");
}

#[test]
fn reads_fields_and_dependencies() {
    let doc = layout();
    let fields = visual_fields(&doc, None, "visual1").unwrap();
    assert_eq!(fields["count"], 2);
    assert_eq!(fields["select"][0]["entity"], "Sales");
    assert_eq!(fields["select"][0]["property"], "Amount");
    assert_eq!(fields["select"][0]["aggregation"], "sum");
    assert_eq!(fields["filters"][0]["property"], "Country");

    let deps = dependencies(&doc).unwrap();
    assert_eq!(deps["summary"]["pages"], 2);
    assert_eq!(deps["summary"]["visuals"], 2);
    assert!(deps["field_usage"]
        .as_array()
        .unwrap()
        .iter()
        .any(|field| field["field"] == "Sum(Sales.Amount)"));
}

#[test]
fn validates_model_references_for_array_and_object_schema_shapes() {
    let doc = layout();
    let schema = json!({
        "tables": {
            "Sales": {
                "columns": ["Amount", "Quantity", "Country"],
                "measures": ["Total"]
            }
        }
    });
    assert_eq!(find_broken_references(&doc, &schema).unwrap()["count"], 0);

    let missing = json!({
        "tables": [{
            "name": "Sales",
            "columns": ["Amount", "Country"],
            "measures": []
        }]
    });
    let result = find_broken_references(&doc, &missing).unwrap();
    assert_eq!(result["count"], 1);
    assert_eq!(
        result["broken_references"][0]["field"]["property"],
        "Quantity"
    );
}

#[test]
fn reports_only_unreferenced_static_resources_as_candidates() {
    let doc = json!({
        "sections": [{"config": r#"{"image":"staticResources/logo.png"}"#}]
    });
    let resources = vec![
        "StaticResources/logo.png".to_string(),
        "StaticResources/unused.svg".to_string(),
    ];
    let result = find_orphan_resources(&doc, &resources).unwrap();
    assert_eq!(result["count"], 1);
    assert_eq!(
        result["candidate_orphans"][0]["resource"],
        "StaticResources/unused.svg"
    );
}

#[test]
fn reads_theme_and_bookmarks() {
    let doc = layout();
    let themes =
        json!([{"name": "Electric", "path": "BuiltInThemes/Electric.json", "kind": "builtin"}]);
    let info = theme_info(&doc, themes.as_array().unwrap()).unwrap();
    assert_eq!(info["active"], "Electric");
    assert_eq!(info["custom_theme"]["name"], "Electric");

    let mut doc = layout();
    set_theme(&mut doc, "Electric", themes.as_array().unwrap()).unwrap();
    assert!(set_theme(&mut doc, "Missing", themes.as_array().unwrap()).is_err());

    let bookmarks = bookmarks(&doc).unwrap();
    assert_eq!(bookmarks["count"], 2);
    assert_eq!(bookmarks["bookmarks"][1]["active_page"], "Overview");
    assert_eq!(bookmarks["bookmarks"][1]["hidden_visuals"][0], "visual2");
}

#[test]
fn layout_encoding_round_trips_utf16le() {
    let text = "{\"sections\":[]}";
    let bytes = encode_layout(text);
    assert_eq!(&bytes[..2], &[b'{', 0]);
    assert_eq!(decode_layout(&bytes).unwrap(), text);
    let utf8 = text.as_bytes();
    assert_eq!(decode_layout(utf8).unwrap(), text);
    let raw = parse_layout(&encode_layout(&layout().to_string())).unwrap();
    assert_eq!(list_pages(&raw).unwrap()["count"], 2);
}

#[test]
fn rejects_unknown_pages_and_duplicate_names() {
    let mut doc = layout();
    assert!(get_page(&doc, "Missing").is_err());
    assert!(rename_page(&mut doc, "Overview", "Details").is_err());
    assert!(delete_page(&mut doc, "Overview").is_ok());
    assert!(delete_page(&mut doc, "Details").is_err());
    assert!(delete_page(&mut doc, "Overview").is_err());
    assert!(reorder_pages(&mut doc, &["Overview".to_string()]).is_err());
}
