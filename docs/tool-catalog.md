# Generated MCP tool catalog

Run `file-tools --command catalog` to regenerate this file.

| Tool | Group | Description |
| --- | --- | --- |
| `add_column` | `csv` | Add a new column to the dataframe. |
| `add_report_filter` | `report_layout` | Append one Power BI-compatible filter object to report-level filters. Previews unless dry_run=false. |
| `append_text_file` | `filesystem` | Append UTF-8 text to a file, creating it if missing. |
| `apply_design_system` | `report_layout` | Apply an available theme, compatible visual format patch, and/or page background to selected pages. Preview unless dry_run=false. |
| `apply_file_patch` | `filesystem` | Preview or apply one exact, unique text replacement. dry_run defaults to true; apply uses an atomic write. |
| `apply_layout_template` | `csv` | Apply a portable template returned by create_layout_template to visuals with matching names. Previews unless dry_run=false. |
| `archive_files` | `archive` | Preview or create/extract bounded ZIP archives; extraction rejects unsafe paths and symlinks. |
| `audit_report_accessibility` | `report_layout` | Heuristically audit missing visual titles/alt-text-like fields on a page or across the report. |
| `audit_report_design` | `report_layout` | Audit page layout geometry, duplicate visuals, canvas/background consistency, and active theme. |
| `auto_fit_columns` | `csv` | Estimate and persist widths for columns in the used sheet or an optional A1 range. |
| `batch_apply_patches` | `csv` | Preview or apply up to 50 unique-file exact-match patches; all patches are checked before writes. |
| `batch_format_visuals` | `report_layout` | Apply one compatible formatting object to multiple visuals. Previews unless dry_run=false. |
| `batch_read_files` | `filesystem` | Read up to 50 UTF-8 files in one call under the server's total byte limit. |
| `batch_report_operations` | `report_layout` | Apply ordered field replacements, measure replacements and visual renames as one atomic Report/Layout update. Any invalid operation rolls back the entire batch. Previews unless dry_run=false. |
| `calculate_workbook` | `excel` | Calculate formulas using arithmetic and the supported SUM, AVERAGE, MIN, MAX, COUNT, ABS, and ROUND functions. |
| `change_column_type` | `csv` | Change the data type of a column. |
| `change_visual_type` | `report_layout` | Change a visual's visualType while preserving its current query and formatting. Previews unless dry_run=false. |
| `check_data_quality` | `csv` | Check data quality using the selected validation rules. |
| `check_excel_fidelity` | `excel` | Report whether the pending changes can be saved while keeping every other part of the source workbook. |
| `check_markdown_links` | `markdown` | Check relative inline Markdown links in a file or directory; directories are searched recursively. |
| `clear_filters` | `report_layout` | Clear filters at report, page, visual or all scopes. Page and visual scopes require their identifiers. Previews unless dry_run=false. |
| `clear_history` | `csv` | Clear undo/redo history while keeping the current data. |
| `clear_range` | `excel` | Clear cell values and formulas in a bounded worksheet range; optionally clear format metadata. |
| `clone_workbook` | `excel` | Clone a workbook session, including every worksheet and its data. |
| `close_excel` | `excel` | Close a workbook session and release its in-memory sheets. |
| `close_pbix` | `pbix` | Close a PBIX session and release its in-memory package contents. |
| `close_session` | `csv` | Close and clean up a session. |
| `combine_excel_files` | `excel` | Stack the same sheet from several workbook files into a CSV session by column name. Missing columns become null; dtype mismatches warn unless strict_types=true. |
| `combine_excel_sheets` | `excel` | Stack several worksheets of one workbook into a CSV session by column name. Missing columns become null; dtype mismatches warn unless strict_types=true. |
| `compare_archives` | `archive` | Compare two bounded archives by entry name, size and CRC. |
| `compare_csv_sessions` | `csv` | Compare two CSV sessions by key columns and report added, removed and changed rows. |
| `compare_workbooks` | `excel` | Compare worksheet names, dimensions, and cell values between workbook sessions. |
| `concat_sessions` | `csv` | Stack several CSV sessions into a new session by column name. Missing columns become null; dtype mismatches warn unless strict_types=true. |
| `configure_auto_save` | `csv` | Configure auto-save settings for a session. |
| `copy_file` | `filesystem` | Copy one regular file atomically. Refuses to replace an existing destination unless overwrite is true. |
| `copy_range` | `excel` | Copy a worksheet range to another A1-style cell. |
| `copy_sheet` | `excel` | Copy a worksheet, including its cell data, visibility, and protection settings. |
| `copy_visual_format` | `report_layout` | Copy formatting between visuals of the same visual type. Previews unless dry_run=false. |
| `copy_visual_to_page` | `report_layout` | Copy a visual to a target page, preserving its fields, filters and formatting while giving it a unique name. Previews unless dry_run=false. |
| `create_directory` | `filesystem` | Create a directory inside an allowed root; parent directories are created by default. |
| `create_excel` | `excel` | Create an in-memory workbook session with one or more empty sheets. |
| `create_layout_template` | `csv` | Create a portable JSON layout template from a page's canvas size and visual geometry. Save the returned template and pass it to apply_layout_template. |
| `create_sheet` | `excel` | Create an empty worksheet in a workbook. |
| `create_visual` | `report_layout` | Create a visual from a complete compatible legacy visual-container template on a report page. Previews unless dry_run=false. |
| `delete_excel_columns` | `excel` | Delete columns at a one-based worksheet column index; shifts following cells and metadata left. |
| `delete_excel_rows` | `excel` | Delete rows at a one-based worksheet row index; shifts following cells and metadata up. |
| `delete_file` | `filesystem` | Delete one regular file inside an allowed root. Requires confirm: true; directories and symlinks are refused. |
| `delete_report_page` | `report_layout` | Delete a report page, renumber the remaining pages and remove pods bound to it. The last page cannot be deleted. Previews unless dry_run=false. |
| `delete_rows` | `csv` | Delete rows that match every condition. |
| `delete_sheet` | `excel` | Delete a worksheet; at least one worksheet must remain and one must be visible. |
| `delete_visual` | `report_layout` | Delete one visual from a report page. Previews unless dry_run=false. |
| `describe_data` | `csv` | Compute per-column descriptive statistics on the first bounded number of rows. |
| `detect_outliers` | `csv` | Find numeric outliers using the IQR or z-score method. |
| `diff_files` | `filesystem` | Compare two UTF-8 text files and return a bounded unified diff. |
| `diff_json` | `json_xml` | Compare two JSON files structurally and list added, removed or changed values by JSON Pointer. |
| `disable_auto_save` | `csv` | Disable auto-save for a session and stop its timer. |
| `duplicate_report_page` | `report_layout` | Duplicate a report page with a new internal name and insert it after the original. Previews unless dry_run=false. |
| `duplicate_visual` | `report_layout` | Duplicate a visual on its current page with a new name and positional offset. Previews unless dry_run=false. |
| `equalize_visual_sizes` | `report_layout` | Give selected visuals a common width and height; omitted dimensions come from the first visual. Previews unless dry_run=false. |
| `excel_range_to_session` | `excel` | Load an A1 range of an Excel worksheet into a CSV session. The first row of the range becomes the header unless header=false. Does not modify the workbook. |
| `export_csv` | `csv` | Export session data to CSV, TSV, JSON, Excel, HTML, Markdown or Parquet. CSV/TSV support utf-8, utf-16, utf-16-le and utf-16-be encoding. |
| `export_excel` | `excel` | Export all sheets or one named sheet to a separate XLSX file. |
| `export_history` | `csv` | Export the session history to a JSON or CSV file. |
| `export_report_template` | `report_layout` | Export selected pages, canvas settings and complete visual-container templates as file-tools.report-template.v1 JSON. |
| `extract_archive` | `archive` | Safely extract a ZIP archive with path traversal and symlink checks; defaults to preview. |
| `extract_archive_entry` | `archive` | Extract one validated archive file atomically. |
| `extract_markdown_tables` | `markdown` | Extract Markdown pipe tables into headers and rows. |
| `extract_pbix` | `pbix` | Extract PBIX package components into a destination directory. Existing files are never overwritten. |
| `extract_pdf_text` | `pdf` | Extract text from a PDF, whole document or selected pages. Reports truncated when the character limit is hit. |
| `fill_formula` | `excel` | Fill a formula from a source cell into an A1 range, adjusting relative references. |
| `fill_missing_values` | `csv` | Fill or remove missing values in a session. |
| `filter_rows` | `csv` | Filter rows based on conditions. |
| `find_anomalies` | `csv` | Find missing, statistical, and unusual-pattern anomalies in selected columns. |
| `find_broken_references` | `report_layout` | Find field references absent from a supplied model schema: {tables:[{name,columns:[...],measures:[...]}]} or a tables object keyed by table name. |
| `find_cells` | `excel` | Find values or formulas in a worksheet; regex search is optional and results are capped. |
| `find_duplicate_visuals` | `report_layout` | Find visuals with identical type, query, projections and visual filters. Position and formatting are ignored. |
| `find_field_references` | `report_layout` | Find visuals that reference an exact field name across the report or one page. |
| `find_files_by_content` | `filesystem` | Find files containing a regex match and return one result per matching file. |
| `find_orphan_resources` | `report_layout` | List StaticResources package entries whose path or filename is not referenced by Report/Layout; results are candidates only. |
| `fit_visuals_to_page` | `report_layout` | Uniformly scale and reposition selected visuals so their bounding box fits the page with a margin. Previews unless dry_run=false. |
| `format_json` | `json_xml` | Pretty-print or compact a JSON file; indent 0 compacts and dry_run defaults to true. |
| `format_range` | `excel` | Apply font, fill, border, alignment, and wrapping options to a bounded A1 range. |
| `generate_dashboard` | `report_layout` | Generate multiple report pages from JSON specifications and complete legacy visual-container templates. Requires a source page as a structural seed. Preview unless dry_run=false. |
| `generate_markdown_toc` | `markdown` | Generate a Markdown table of contents from headings without modifying the file. |
| `generate_mobile_layout` | `report_layout` | Generate a portable stacked mobile layout JSON from existing report visuals. This returns a proposal and does not modify the PBIX. |
| `generate_report_from_template` | `report_layout` | Generate pages from a file-tools.report-template.v1 export, using an existing page as a structural seed. Preview unless dry_run=false. |
| `generate_report_page` | `report_layout` | Create one page from a JSON spec containing display_name, optional canvas/background/filters, and visual templates. Uses an existing page as a structural seed. Preview unless dry_run=false. |
| `get_auto_save_status` | `csv` | Get auto-save status for a session. |
| `get_cell_format` | `excel` | Read the stored formatting metadata for a worksheet cell. |
| `get_column_statistics` | `csv` | Compute descriptive statistics for one column. |
| `get_correlation_matrix` | `csv` | Compute Pearson, Spearman, or Kendall tau-b correlations for numeric columns. |
| `get_directory_tree` | `filesystem` | List a directory tree with depth and entry caps; symbolic links are not followed. |
| `get_file_info` | `filesystem` | Get metadata for a file or directory without returning its content. |
| `get_formula_dependencies` | `excel` | Show direct cell references and formulas that depend on the selected cell. |
| `get_formulas` | `excel` | List formulas, optionally filtered by worksheet and A1 range. |
| `get_history` | `csv` | Get operation history for a session. |
| `get_markdown_links` | `markdown` | List inline Markdown links, including valid and external links, with source file and line. |
| `get_markdown_outline` | `markdown` | List Markdown ATX headings, their levels, and 1-based line numbers. |
| `get_markdown_references` | `markdown` | List Markdown reference definitions and report reference-style links without definitions. |
| `get_memory_usage` | `server` | Report measured process RSS and estimated DataFrame sizes per session. Estimates do not guarantee an absolute RSS ceiling. |
| `get_page_dependencies` | `report_layout` | Analyze visuals, unique fields, page filters and bookmarks associated with one page. |
| `get_pbix_info` | `pbix` | Return PBIX package metadata and supported operations. DataModel remains opaque; supported text patches are Report, Metadata, and DiagramLayout. |
| `get_report_dependencies` | `report_layout` | Summarize report dependencies: page and visual counts, field usage across visuals and the bookmarks that reference them. |
| `get_report_filters` | `report_layout` | Read filters at report, page, visual or all scope. Scope defaults to report; page and visual scopes require their identifiers. |
| `get_report_page` | `report_layout` | Return one report page with its settings, filters and visual summaries. Accepts the internal page name, display name or index. |
| `get_report_theme` | `report_layout` | Return the active, base and custom theme plus theme resources available in the PBIX package. |
| `get_schema` | `csv` | Return column names, Polars dtypes, and observed nullability for a session. |
| `get_server_info` | `server` | Get information about the CSV Editor capabilities. |
| `get_server_metrics` | `server` | Report per-tool call counts, error counts and latency, plus process uptime. |
| `get_session_info` | `csv` | Get information about a specific session. |
| `get_session_resources` | `csv` | Report one session's data size, history length and on-disk checkpoint footprint. |
| `get_sheet_info` | `excel` | Get a worksheet's used range, dimensions, columns, visibility, and protection state. |
| `get_slicer_sync` | `report_layout` | Read a slicer's syncGroup and visibility state. |
| `get_statistics` | `csv` | Compute descriptive statistics for numeric columns. |
| `get_unique_values` | `csv` | List distinct values and occurrence counts for one column. |
| `get_used_range` | `excel` | Get the worksheet's used cell range. |
| `get_value_counts` | `csv` | Count typed values and a distinct null bucket for one column. |
| `get_visual_dependencies` | `report_layout` | Analyze the fields, filters and visual interaction overrides used by one visual. |
| `get_visual_fields` | `report_layout` | Return the fields a visual uses, grouped into projections, query selects and query filters with entity/property/aggregation details. |
| `get_visual_format` | `report_layout` | Read the formatting buckets (objects, vcObjects and visualStyles) for a visual. |
| `get_visual_info` | `report_layout` | Return full details for one visual: config, query, filters, projections and title. Accepts a visual name or page-scoped index. |
| `get_visual_interactions` | `report_layout` | Read the page's visualInteractions overrides. An empty array means visuals use default interaction behavior. |
| `get_visual_position` | `report_layout` | Return a visual's container position and its config layout position (x, y, width, height, z). |
| `get_workbook_info` | `excel` | Get workbook file metadata and per-sheet dimensions and columns. |
| `group_by_aggregate` | `csv` | Group data and apply aggregation functions. |
| `group_visuals` | `report_layout` | Group selected visuals when their existing layout schema exposes groupId. Returns unsupported_visual_grouping without mutation otherwise. |
| `health_check` | `server` | Check the health status of the CSV Editor. |
| `insert_excel_columns` | `excel` | Insert one or more columns at a one-based worksheet column index; shifts cells and metadata right. |
| `insert_excel_rows` | `excel` | Insert one or more rows at a one-based worksheet row index; shifts cells and metadata down. |
| `insert_rows` | `csv` | Insert rows into a session at the end or at a zero-based position. |
| `inspect_archive` | `archive` | Inspect a bounded ZIP or Office package archive and infer its format. |
| `inspect_workbook_features` | `excel` | List the parts of the source XLSX (charts, images, pivot tables, VBA, ...) and which features a format-preserving save keeps. |
| `join_sessions` | `csv` | Join two CSV sessions on key columns into a new session (inner, left, full, semi, anti). |
| `list_archive_entries` | `archive` | List validated entries in a bounded ZIP or Office package archive. |
| `list_files` | `filesystem` | List files and directories inside an allowed root, optionally recursively. Results are capped and report truncated. |
| `list_report_bookmarks` | `report_layout` | List report bookmarks as a flat tree with parent/depth, target page, hidden visuals and visual override counts. |
| `list_report_pages` | `report_layout` | List report pages in a loaded PBIX session, including internal name, display name, ordinal, active flag and visual/filter counts. |
| `list_report_visuals` | `report_layout` | List visuals across a loaded PBIX report, or only one page when page is provided. Includes type, title, position and field roles. |
| `list_sessions` | `csv` | List all active sessions. |
| `list_sheets` | `excel` | List workbook worksheets in their current order with size and state metadata. |
| `load_csv` | `csv` | Load a CSV file into a session. |
| `load_csv_from_content` | `csv` | Load CSV data from string content. |
| `load_csv_from_url` | `csv` | Load CSV data from a URL. |
| `load_data_file` | `csv` | Load a CSV, TSV, JSON Lines or Parquet file into a session. |
| `load_excel` | `excel` | Load every worksheet from an Excel workbook into a multi-sheet session. |
| `load_pbix` | `pbix` | Load a PBIX ZIP package into a session. Package and uncompressed contents are bounded by the configured file size limit. |
| `lock_visuals` | `report_layout` | Lock or unlock selected visuals only when an existing boolean lock field is present in the layout schema. Previews unless dry_run=false. |
| `merge_cells` | `excel` | Merge a worksheet range. |
| `move_file` | `filesystem` | Move or rename one regular file. Refuses to replace an existing destination unless overwrite is true. |
| `move_range` | `excel` | Move a worksheet range to another A1-style cell. |
| `move_sheet` | `excel` | Move a worksheet to a one-based position in the workbook. |
| `optimize_report_layout` | `report_layout` | Reflow every visual on one page into a uniform grid fitted to its canvas. Preview unless dry_run=false. |
| `pack_archive` | `archive` | Pack files from a directory into a ZIP archive, preserving relative paths; defaults to preview. |
| `patch_json` | `json_xml` | Apply RFC 6902 JSON Patch operations to a file; dry_run defaults to true and a failed operation writes nothing. |
| `patch_pbix_component` | `pbix` | Replace the full contents of an existing UTF-8 Report, Metadata, or DiagramLayout component. Binary and DataModel components cannot be patched. |
| `patch_toml` | `yaml_toml` | Edit TOML by dot + index path using set, remove or insert; comments and formatting outside the edited value are kept and dry_run defaults to true. |
| `patch_xml` | `json_xml` | Edit XML by selector using set_text, set_attribute, remove_attribute, remove_element, insert_child or replace_element; dry_run defaults to true. |
| `patch_yaml` | `yaml_toml` | Edit YAML by dot + index path using set, remove or insert; comments and formatting outside the edited value are kept and dry_run defaults to true. |
| `pdf_info` | `pdf` | Inspect a PDF: version, page count, encryption flag and document metadata. |
| `pivot_table` | `csv` | Pivot a CSV session from long to wide format into a new session. |
| `powerbi_dax_dependency` | `powerbi_model` | Build a measure dependency graph by matching bracket references to measures in a static semantic model. |
| `powerbi_dax_explainer` | `powerbi_model` | Return a structured, heuristic explanation of a measure's DAX expression, functions, and referenced measures. |
| `powerbi_dax_generator` | `powerbi_model` | Infer a simple DAX measure template from a business requirement when the operation and model objects are unambiguous; returns clarification questions when inference is uncertain. |
| `powerbi_dax_optimizer` | `powerbi_model` | Suggest cautious optimization checks for measures using iterators, FILTER, ADDCOLUMNS, or nested CALCULATE; does not claim unproven rewrites are equivalent. |
| `powerbi_dax_query_runner` | `powerbi_model` | Run a read-only DAX query against Power BI Service Execute Queries API. Configure POWERBI_ACCESS_TOKEN; optionally provide before/after queries to compare elapsed time and results. |
| `powerbi_dax_reviewer` | `powerbi_model` | Review DAX measures for structural errors and logic/performance patterns that need inspection; findings include evidence and are heuristic. |
| `powerbi_dax_test_generator` | `powerbi_model` | Generate DAX query templates to test a measure's current value, blank behavior, and consistency across evaluation contexts; expected business values must be supplied separately. |
| `powerbi_dax_to_sql` | `powerbi_model` | Translate only a conservative subset of native DAX aggregations to SQL; reports unsupported expressions without guessing. |
| `powerbi_measure_analyzer` | `powerbi_model` | List measures and infer static report usage from PBIR or PBIR-Legacy definitions when available. |
| `powerbi_model_diff` | `powerbi_model` | Compare supported semantic model structures and report table, column, measure, and relationship changes. |
| `powerbi_model_documenter` | `powerbi_model` | Generate a Markdown data dictionary; writes atomically only when output_path is provided. |
| `powerbi_model_explorer` | `powerbi_model` | Explore tables, columns, measures, relationships, and parser diagnostics in a TMDL, TMSL/model.bim, or PBIP semantic model. |
| `powerbi_model_linter` | `powerbi_model` | Run heuristic static checks for disconnected tables, duplicate column names, and iterator usage; findings include evidence and limitations. |
| `powerbi_relationship_analyzer` | `powerbi_model` | Analyze relationship endpoints, cardinality and filter direction, and identify tables without relationships. Static checks flag possible ambiguity for review. |
| `powerbi_report_consistency` | `powerbi_report` | Audit report layout plus color, font-family, font-size, and visual-spacing consistency signals. Findings are heuristic; palette variation can be intentional. |
| `powerbi_report_documenter` | `powerbi_report` | Generate a Markdown report document covering pages, visuals, field mappings, filters, bookmarks, theme, and summary dependencies. Writes only when output_path is provided. |
| `powerbi_theme_manager` | `powerbi_report` | Read, validate, create, or edit a Power BI theme JSON. New themes are returned or written only to output_path; editing an embedded theme previews by default and applies to the PBIX only with dry_run=false. |
| `preview_data` | `csv` | Preview CSV rows with head, tail, pagination, and optional column selection. |
| `preview_excel_changes` | `excel` | Preview the cell changes a format-preserving save would write, plus any change it cannot preserve. |
| `profile_data` | `filesystem` | Profile nulls, duplicate rows, distinct counts, and common values on a bounded sample. |
| `protect_sheet` | `excel` | Protect a worksheet with an optional password. Worksheet protection does not encrypt workbook data. |
| `query_json` | `json_xml` | Query a JSON file with a JSON Pointer or a JSONPath subset ($, .key, ['key'], [n], [*], ..key, ..*). |
| `query_sql` | `csv` | Run one read-only SELECT over CSV sessions registered as tables. Supports WHERE, JOIN, GROUP BY, ORDER BY and LIMIT; writes, other tables and unknown functions are rejected. Returns a preview, or a new session when create_session=true. |
| `read_archive_entry` | `archive` | Read one archive entry; UTF-8 is returned as text and binary data as hex, capped at 4 MiB. |
| `read_cell` | `excel` | Read a cell value and its formula and format metadata. |
| `read_file` | `filesystem` | Read a UTF-8 text file inside an allowed root. Rejects files over the byte limit or invalid UTF-8. |
| `read_file_bytes` | `filesystem` | Read a bounded byte range from any regular file and return hexadecimal data. |
| `read_file_lines` | `filesystem` | Read a bounded range of UTF-8 text lines from a file. |
| `read_json` | `json_xml` | Read a JSON file, optionally a subtree selected by an RFC 6901 JSON Pointer. |
| `read_markdown_section` | `markdown` | Read the body under a Markdown heading, up to the next heading of the same or higher level. |
| `read_pbix_component` | `pbix` | Read a PBIX component as UTF-8 text or base64, limited to 4 MiB. |
| `read_range` | `excel` | Read a bounded A1-style worksheet range. |
| `read_toml` | `yaml_toml` | Read a TOML file, optionally narrowing to one dot + index path such as server.ports[0].name. |
| `read_xml` | `json_xml` | Read an XML file as a nested tree, optionally narrowed by an element selector such as /root/item[2] or //item. |
| `read_yaml` | `yaml_toml` | Read a YAML file, optionally narrowing to one dot + index path such as server.ports[0].name. |
| `recommend_visual_types` | `report_layout` | Recommend Power BI visual types deterministically from column names, data_type values, and an optional analytical intent. |
| `redo` | `csv` | Redo a previously undone operation. |
| `remove_columns` | `csv` | Remove columns from the dataframe. |
| `remove_duplicates` | `csv` | Remove duplicate rows from a session. |
| `remove_report_filter` | `report_layout` | Remove one report-level filter by its name or zero-based index. Previews unless dry_run=false. |
| `rename_columns` | `csv` | Rename columns in the dataframe. |
| `rename_report_page` | `report_layout` | Rename a report page display name. Page names stay stable so bookmark references remain valid. Previews unless dry_run=false. |
| `rename_sheet` | `excel` | Rename a worksheet while preserving its data and settings. |
| `rename_visuals_batch` | `report_layout` | Rename multiple visuals with page-scoped collision checks. Previews unless dry_run=false. |
| `render_report_wireframe` | `report_layout` | Render one report page as an SVG wireframe. Visual labels are XML-escaped and can be disabled. |
| `reorder_report_pages` | `report_layout` | Reorder every report page. Supply all internal or display names once; ordinals and the active page index are updated. Previews unless dry_run=false. |
| `replace_archive_entry` | `archive` | Replace one file entry and atomically rebuild a validated ZIP archive; defaults to preview. |
| `replace_cells` | `excel` | Replace matching values in a worksheet, optionally using regex. |
| `replace_field_references` | `report_layout` | Replace a field reference in visual projections and semantic queries, optionally limited to one page. Previews unless dry_run=false. |
| `replace_markdown_section` | `markdown` | Replace the body under a Markdown heading while preserving the heading and the rest of the file. |
| `replace_measure_references` | `report_layout` | Replace measure references in visual projections and semantic queries, optionally limited to one page. Previews unless dry_run=false. |
| `reset_visual_format` | `report_layout` | Remove formatting buckets so the visual falls back to default formatting. Previews unless dry_run=false. |
| `resize_report_page` | `report_layout` | Set a report page canvas size in pixels. Previews unless dry_run=false. |
| `resize_visual` | `report_layout` | Resize a visual, updating the container and matching config layout position. Width and height must be positive. Previews unless dry_run=false. |
| `restore_to_operation` | `csv` | Restore the session to the state after a specific revision. |
| `save_csv` | `csv` | Save session data to a CSV file. |
| `save_excel` | `excel` | Save every sheet in a workbook session to an XLSX file. |
| `save_excel_preserving_format` | `excel` | Save by patching only the changed cell values in the source XLSX, keeping charts, images, pivot tables, tables, VBA and every other part byte for byte. |
| `save_pbix` | `pbix` | Save the session as a new PBIX file. The source path cannot be overwritten and existing output files are refused. |
| `search_files` | `filesystem` | Find files and directories whose name contains a query string (case-insensitive), optionally recursively. |
| `search_markdown` | `markdown` | Search Markdown literal text in a file or recursively in a directory; defaults to case-insensitive and returns at most 200 matches. |
| `search_pdf_text` | `pdf` | Search a PDF's text layer for a query and return matching pages with snippets. |
| `select_columns` | `csv` | Select specific columns from the dataframe. |
| `session_to_excel_range` | `excel` | Write a CSV session into an Excel worksheet starting at a cell. include_header=true needs a row-1 start cell; the workbook is not saved. Optionally write only the named columns. |
| `set_column_visibility` | `csv` | Hide or show a one-based worksheet column. |
| `set_column_width` | `csv` | Set a worksheet column width in Excel character units (0 to 255). |
| `set_conditional_formatting` | `csv` | Add a numeric conditional formatting rule to an A1 range. |
| `set_drillthrough_fields` | `report_layout` | Set drillthrough filters and a matching Report/Layout pod binding on a target page. Provide the complete compatible filter and pod payloads. Previews unless dry_run=false. |
| `set_formula` | `excel` | Write a formula into a cell or range, translating relative references across the range. |
| `set_freeze_panes` | `csv` | Freeze the specified number of leading rows and columns; use zero for either axis to leave it unfrozen. |
| `set_number_format` | `csv` | Set an Excel custom number format on an A1 range, such as currency, percentage, or date. |
| `set_page_background` | `csv` | Set the page's Power BI-compatible background array in section.config.background. Previews unless dry_run=false. |
| `set_page_filters` | `report_layout` | Replace page-level filters with a compatible legacy Report/Layout filter array. Previews unless dry_run=false. |
| `set_page_layout` | `csv` | Set paper size, page orientation, and page margins in inches. |
| `set_print_area` | `csv` | Set or clear the worksheet print area using an A1 range. |
| `set_report_theme` | `report_layout` | Switch the report custom theme to a theme available in the package, updating both the theme collection and top-level theme. Previews unless dry_run=false. |
| `set_row_height` | `csv` | Set a worksheet row height in points (0 to 409). |
| `set_row_visibility` | `csv` | Hide or show a one-based worksheet row. |
| `set_sheet_visibility` | `excel` | Set a worksheet to visible, hidden, or very_hidden. A workbook must keep a visible sheet. |
| `set_slicer_sync` | `report_layout` | Assign slicers on multiple pages to one syncGroup; optional visible values control each copy's page visibility. Previews unless dry_run=false. |
| `set_visual_axes` | `report_layout` | Set categoryAxis (X) and valueAxis (Y) settings in singleVisual.objects. |
| `set_visual_background` | `report_layout` | Deep-merge compatible background settings into singleVisual.vcObjects.background. |
| `set_visual_border` | `report_layout` | Deep-merge compatible border settings into singleVisual.vcObjects.border. |
| `set_visual_colors` | `report_layout` | Deep-merge compatible color settings into singleVisual.objects.dataPoint. |
| `set_visual_fields` | `report_layout` | Replace a visual's complete projections and semantic query. Provide a compatible query and projections pair. Previews unless dry_run=false. |
| `set_visual_filters` | `report_layout` | Replace one visual's filters with a compatible legacy Report/Layout filter array. Previews unless dry_run=false. |
| `set_visual_format` | `report_layout` | Deep-merge compatible legacy formatting properties into a visual. Previews unless dry_run=false. |
| `set_visual_interactions` | `report_layout` | Replace page visualInteractions using source/target/type entries: Default, DataFilter, HighlightFilter or NoFilter. Previews unless dry_run=false. |
| `set_visual_labels` | `report_layout` | Deep-merge compatible data label settings into singleVisual.objects.labels. |
| `set_visual_legend` | `report_layout` | Deep-merge compatible legend settings into singleVisual.objects.legend. |
| `set_visual_position` | `report_layout` | Move a visual on its page, updating the container and matching config layout position. Previews unless dry_run=false. |
| `set_visual_sort` | `report_layout` | Replace a visual's semantic Query.OrderBy array. Previews unless dry_run=false. |
| `set_visual_spacing` | `report_layout` | Lay selected visuals out in horizontal or vertical order with a fixed gap. The first visual anchors the sequence. Previews unless dry_run=false. |
| `set_visual_tooltip` | `report_layout` | Deep-merge compatible tooltip settings into singleVisual.objects.tooltips. |
| `set_visual_visibility` | `report_layout` | Set visual visibility using the legacy visual container's isHidden flag. Previews unless dry_run=false. |
| `set_visual_z_order` | `report_layout` | Set a visual's z-order in both the container and config layout positions. Previews unless dry_run=false. |
| `snap_visuals_to_grid` | `report_layout` | Snap every visual, or selected visuals, to the nearest grid point. Previews unless dry_run=false. |
| `sort_data` | `csv` | Sort data by columns. |
| `split_excel_by_column` | `excel` | Split a CSV session into one XLSX file per distinct value of a column. dry_run defaults to true and previews the groups and destinations. |
| `split_session` | `csv` | Split a session into one new session per distinct value of a column. Returns the new session ids; capped at 50 groups. |
| `transpose_data` | `csv` | Transpose a session into a new session: rows become columns. keep_names_as names the column that receives the original column names. |
| `trigger_manual_save` | `csv` | Trigger a manual save for a session. |
| `undo` | `csv` | Undo the last operation in a session. |
| `ungroup_visuals` | `report_layout` | Remove groupId from selected visuals when their existing layout schema exposes it. Previews unless dry_run=false. |
| `unmerge_cells` | `excel` | Unmerge a worksheet range. |
| `unpivot_table` | `csv` | Unpivot (melt) a session from wide to long into a new session: id columns repeat, a variable column holds the source column name and a value column holds the value. |
| `unprotect_sheet` | `excel` | Remove worksheet protection when the supplied password matches the session setting. |
| `update_column` | `csv` | Update values in a specific column. |
| `update_report_filters` | `report_layout` | Replace the filter array at report, page or visual scope. Filters are stored back as the layout's stringified array. Previews unless dry_run=false. |
| `update_rows` | `csv` | Set column values on the rows that match every condition. |
| `update_visual_properties` | `report_layout` | Deep-merge an object into a visual's config, defaulting to /singleVisual and restricted to that subtree. Previews unless dry_run=false. |
| `update_visual_title` | `report_layout` | Set a visual title literal and visibility. Existing title styling is preserved. Previews unless dry_run=false. |
| `upsert_rows` | `csv` | Upsert rows by key: replace the rows whose key matches an incoming row, then append the rest. Null or duplicate incoming keys are rejected. |
| `validate_excel` | `excel` | Check that an Excel workbook opens without creating a session; reports sheets, dimensions, used ranges and merged-range counts. |
| `validate_formulas` | `excel` | Validate stored formula syntax and identify circular references. |
| `validate_json` | `json_xml` | Validate JSON syntax and report the error line, column and top-level type without modifying the file. |
| `validate_markdown_headings` | `markdown` | Report duplicate heading titles, multiple H1 headings, and skipped heading levels with line numbers. |
| `validate_markdown_images` | `markdown` | Find inline Markdown images with missing alt text or missing local targets. |
| `validate_pbix` | `pbix` | Validate PBIX ZIP structure and required package markers: [Content_Types].xml, Version, and DataModel. |
| `validate_report_layout` | `report_layout` | Check one page for invalid geometry, canvas overflow and visible visual overlaps. |
| `validate_schema` | `csv` | Validate a session against per-column schema rules. |
| `write_cell` | `excel` | Write a value or formula to a worksheet cell. |
| `write_file` | `filesystem` | Write a UTF-8 text file atomically. Refuses to replace an existing file unless overwrite is true. |
| `write_range` | `excel` | Write a rectangular matrix beginning at the supplied A1-style range start. |
