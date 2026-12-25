//! Guarded SQL over session snapshots.
//!
//! A query is parsed with `sqlparser` and checked before Polars sees it: it must
//! be exactly one `SELECT` statement, it must not write (`INTO`), every table it
//! names must be a registered alias, and every function it calls must be on the
//! allowlist. Only then is it executed through `polars-sql`.

use std::ops::ControlFlow;

use polars::prelude::{DataFrame, IntoLazy, LazyFrame};
use sqlparser::ast::{Expr, ObjectNamePart, Query, SetExpr, Statement, Visit, Visitor};
use sqlparser::dialect::GenericDialect;
use sqlparser::parser::Parser;

use crate::features::csv::service::ServiceError;

/// Functions a query may call. Aggregates, string, numeric and date helpers
/// that `polars-sql` implements; anything else is rejected.
const ALLOWED_FUNCTIONS: &[&str] = &[
    // aggregates
    "count",
    "sum",
    "avg",
    "mean",
    "min",
    "max",
    "median",
    "stddev",
    "stddev_samp",
    "stddev_pop",
    "var",
    "var_samp",
    "var_pop",
    "first",
    "last",
    "group_concat",
    "string_agg",
    "array_agg",
    // string
    "lower",
    "upper",
    "trim",
    "ltrim",
    "rtrim",
    "length",
    "char_length",
    "character_length",
    "concat",
    "concat_ws",
    "substr",
    "substring",
    "replace",
    "starts_with",
    "ends_with",
    "left",
    "right",
    "strpos",
    "position",
    "split_part",
    "regexp_like",
    "regexp_replace",
    // numeric
    "abs",
    "ceil",
    "ceiling",
    "floor",
    "round",
    "trunc",
    "sqrt",
    "power",
    "pow",
    "exp",
    "ln",
    "log",
    "log2",
    "log10",
    "mod",
    "sign",
    "random",
    // null / conditional
    "coalesce",
    "ifnull",
    "nullif",
    "greatest",
    "least",
    "if",
    // date / time
    "date_part",
    "date_trunc",
    "extract",
    "now",
    "current_date",
    "current_timestamp",
    "to_date",
    "strftime",
    "date",
    // casting / misc
    "cast",
    "array_to_string",
];

/// Parses and validates `query`, returning the single parsed statement.
///
/// Rejects anything that is not one read-only `SELECT` over the given aliases.
pub fn validate_query(query: &str, aliases: &[String]) -> Result<Statement, ServiceError> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err(ServiceError::InvalidSql("the query is empty".to_string()));
    }
    let statements = Parser::parse_sql(&GenericDialect {}, trimmed)
        .map_err(|error| ServiceError::InvalidSql(error.to_string()))?;
    if statements.len() != 1 {
        return Err(ServiceError::InvalidSql(format!(
            "expected exactly one statement, got {}",
            statements.len()
        )));
    }
    let statement = statements
        .into_iter()
        .next()
        .ok_or_else(|| ServiceError::InvalidSql("no statement".to_string()))?;
    match &statement {
        Statement::Query(_) => {}
        other => {
            return Err(ServiceError::ForbiddenSql(format!(
                "only SELECT queries are allowed, got {other}"
            )))
        }
    }

    // SELECT ... INTO writes a table.
    let mut into_guard = IntoGuard;
    flow_to_result(statement.visit(&mut into_guard))?;

    // Every table must be a registered alias.
    flow_to_result(sqlparser::ast::visit_relations(&statement, |name| {
        let table = relation_name(name);
        match table {
            Some(table) if aliases.iter().any(|alias| alias == &table) => ControlFlow::Continue(()),
            Some(table) => ControlFlow::Break(ServiceError::UnknownTable(table)),
            None => ControlFlow::Break(ServiceError::UnknownTable(name.to_string())),
        }
    }))?;

    // Every function must be on the allowlist.
    flow_to_result(sqlparser::ast::visit_expressions(&statement, |expr| {
        if let Expr::Function(function) = expr {
            let name = relation_name(&function.name).unwrap_or_default();
            if !ALLOWED_FUNCTIONS.contains(&name.to_ascii_lowercase().as_str()) {
                return ControlFlow::Break(ServiceError::ForbiddenSql(format!(
                    "function {name} is not allowed"
                )));
            }
        }
        ControlFlow::Continue(())
    }))?;

    Ok(statement)
}

/// Turns a visitor's early exit into a `Result`.
fn flow_to_result(flow: ControlFlow<ServiceError, ()>) -> Result<(), ServiceError> {
    match flow {
        ControlFlow::Continue(()) => Ok(()),
        ControlFlow::Break(error) => Err(error),
    }
}

/// Rejects `SELECT ... INTO`, which writes a table.
struct IntoGuard;

impl Visitor for IntoGuard {
    type Break = ServiceError;

    fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<Self::Break> {
        if let SetExpr::Select(select) = query.body.as_ref() {
            if select.into.is_some() {
                return ControlFlow::Break(ServiceError::ForbiddenSql(
                    "SELECT ... INTO is not allowed".to_string(),
                ));
            }
        }
        ControlFlow::Continue(())
    }
}

/// The final identifier of a possibly qualified name (`schema.table` -> `table`).
fn relation_name(name: &sqlparser::ast::ObjectName) -> Option<String> {
    match name.0.last()? {
        ObjectNamePart::Identifier(ident) => Some(ident.value.clone()),
        ObjectNamePart::Function(_) => None,
    }
}

/// Runs a validated query over the given `(alias, frame)` tables.
///
/// The frames are registered as lazy tables; the caller collects the result so
/// it can apply its own row limit first.
pub fn run_query(tables: &[(String, DataFrame)], query: &str) -> Result<LazyFrame, ServiceError> {
    let mut context = polars::sql::SQLContext::new();
    for (alias, frame) in tables {
        context.register(alias, frame.clone().lazy());
    }
    context
        .execute(query)
        .map_err(|error| ServiceError::InvalidSql(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use polars::prelude::*;

    fn aliases() -> Vec<String> {
        vec!["sales".to_string()]
    }

    fn sales() -> DataFrame {
        df!(
            "region" => ["North", "South", "North"],
            "revenue" => [100.0, 250.0, 300.0],
        )
        .unwrap()
    }

    #[test]
    fn accepts_a_read_only_select_over_a_registered_table() {
        let statement = validate_query(
            "SELECT region, SUM(revenue) AS total FROM sales GROUP BY region ORDER BY region",
            &aliases(),
        )
        .unwrap();
        assert!(matches!(statement, Statement::Query(_)));
    }

    #[test]
    fn rejects_writes_and_multiple_statements() {
        let error = validate_query("DELETE FROM sales", &aliases()).unwrap_err();
        assert_eq!(error.code(), "forbidden_sql");

        let error = validate_query("SELECT 1; SELECT 2", &aliases()).unwrap_err();
        assert_eq!(error.code(), "invalid_sql");

        let error = validate_query("SELECT * INTO t2 FROM sales", &aliases()).unwrap_err();
        assert_eq!(error.code(), "forbidden_sql");
    }

    #[test]
    fn rejects_unknown_tables_and_functions() {
        let error = validate_query("SELECT * FROM other", &aliases()).unwrap_err();
        assert_eq!(error.code(), "unknown_table");
        assert!(error.to_string().contains("other"), "{error}");

        let error = validate_query("SELECT read_csv('x') FROM sales", &aliases()).unwrap_err();
        assert_eq!(error.code(), "forbidden_sql");
        assert!(error.to_string().contains("read_csv"), "{error}");
    }

    #[test]
    fn rejects_empty_and_garbage_queries() {
        assert_eq!(
            validate_query("   ", &aliases()).unwrap_err().code(),
            "invalid_sql"
        );
        assert_eq!(
            validate_query("SELEKT nope", &aliases())
                .unwrap_err()
                .code(),
            "invalid_sql"
        );
    }

    #[test]
    fn executes_a_group_by_and_returns_the_result() {
        let lazy = run_query(
            &[("sales".to_string(), sales())],
            "SELECT region, SUM(revenue) AS total FROM sales GROUP BY region ORDER BY region",
        )
        .unwrap();
        let mut out = lazy.collect().unwrap();
        out = out.sort(["region"], Default::default()).unwrap();
        assert_eq!(out.height(), 2);
        assert_eq!(
            out.get_column_names()
                .iter()
                .map(|n| n.as_str())
                .collect::<Vec<_>>(),
            vec!["region", "total"]
        );
        let totals = out.column("total").unwrap();
        assert_eq!(totals.get(0).unwrap(), AnyValue::Float64(400.0));
        assert_eq!(totals.get(1).unwrap(), AnyValue::Float64(250.0));
    }
}
