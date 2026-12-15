use super::*;
use crate::design::DesignColumn;

fn object() -> Object {
    Object {
        name: "orders".into(),
        scope: "shop".into(),
        ..Default::default()
    }
}

fn columns() -> Vec<ColumnDefinition> {
    ["customer_id", "region_id"]
        .into_iter()
        .map(|name| ColumnDefinition {
            name: name.into(),
            data_type: "INTEGER".into(),
            nullable: "YES".into(),
            ..Default::default()
        })
        .collect()
}

fn index() -> DesignIndex {
    DesignIndex {
        name: "orders_customer".into(),
        index_type: "UNIQUE".into(),
        method: "BTREE".into(),
        columns: vec![DesignColumn {
            name: "customer_id".into(),
            descending: false,
        }],
        ..Default::default()
    }
}

fn foreign_key() -> ForeignKeyDefinition {
    ForeignKeyDefinition {
        name: "orders_customer_fk".into(),
        columns: vec!["customer_id".into(), "region_id".into()],
        reference_table: "customers".into(),
        reference_columns: vec!["id".into(), "region_id".into()],
        on_delete: ReferentialAction::Cascade,
        on_update: ReferentialAction::SetNull,
        ..Default::default()
    }
}

#[test]
fn renders_mysql_index_and_composite_foreign_key_for_the_selected_database() {
    let mut index = index();
    index.comment = "customer's orders".into();
    let sql = build_create_table_with_relations(
        "mariadb",
        &object(),
        &columns(),
        &[index],
        &[foreign_key()],
    )
    .unwrap();
    assert!(sql.contains("FOREIGN KEY (`customer_id`, `region_id`) REFERENCES `shop`.`customers` (`id`, `region_id`) ON DELETE CASCADE ON UPDATE SET NULL"));
    assert!(sql.contains(") ENGINE=InnoDB;"));
    assert!(sql.contains("CREATE UNIQUE INDEX `orders_customer` ON `shop`.`orders` (`customer_id`) USING BTREE COMMENT 'customer''s orders';"));
}

#[test]
fn uses_postgres_schema_for_targets_and_quotes_references_as_identifiers() {
    let mut key = foreign_key();
    key.reference_scope = "sales.team".into();
    key.reference_table = "customer\"history".into();
    let mut index = index();
    index.comment = "customer's orders".into();
    let sql =
        build_create_table_with_relations("postgres", &object(), &columns(), &[index], &[key])
            .unwrap();
    assert!(sql.contains("REFERENCES \"sales.team\".\"customer\"\"history\""));
    assert!(sql.contains(
        "CREATE UNIQUE INDEX \"orders_customer\" ON \"orders\" USING BTREE (\"customer_id\");"
    ));
    assert!(sql.contains("COMMENT ON INDEX \"orders_customer\" IS E'customer''s orders';"));
}

#[test]
fn keeps_sqlite_references_local_and_places_schema_on_an_attached_index() {
    let mut table = object();
    table.schema = "archive".into();
    let sql = build_create_table_with_relations(
        "sqlite",
        &table,
        &columns(),
        &[index()],
        &[foreign_key()],
    )
    .unwrap();
    assert!(sql.contains("CREATE TABLE \"archive\".\"orders\""));
    assert!(sql.contains("REFERENCES \"customers\""));
    assert!(sql.contains("CREATE UNIQUE INDEX \"archive\".\"orders_customer\" ON \"orders\""));
    let mut key = foreign_key();
    key.reference_scope = "main".into();
    assert!(build_create_table_with_relations("sqlite", &table, &columns(), &[], &[key]).is_err());
}

#[test]
fn rejects_invalid_relations_before_returning_any_sql() {
    let mut key = foreign_key();
    key.reference_columns.pop();
    assert!(
        build_create_table_with_relations("mysql", &object(), &columns(), &[], &[key]).is_err()
    );

    let mut fields = columns();
    fields[0].key = "PRI".into();
    assert!(
        build_create_table_with_relations("postgres", &object(), &fields, &[], &[foreign_key()])
            .is_err()
    );

    let mut index = index();
    index.columns[0].name = "old_name".into();
    assert!(
        build_create_table_with_relations("postgres", &object(), &columns(), &[index], &[])
            .is_err()
    );
    let mut key = foreign_key();
    key.on_delete = ReferentialAction::SetDefault;
    assert!(
        build_create_table_with_relations("mysql", &object(), &columns(), &[], &[key]).is_err()
    );
    assert!(ReferentialAction::parse("CASCADE; DROP TABLE demo").is_err());
}

#[test]
fn creates_unique_index_before_self_reference_to_it() {
    let mut key = foreign_key();
    key.reference_table = "orders".into();
    key.columns = vec!["region_id".into()];
    key.reference_columns = vec!["customer_id".into()];
    let sql =
        build_create_table_with_relations("postgres", &object(), &columns(), &[index()], &[key])
            .unwrap();
    assert!(sql.find("CREATE UNIQUE INDEX").unwrap() < sql.find("ALTER TABLE").unwrap());
    assert!(sql.contains("ALTER TABLE \"orders\" ADD CONSTRAINT"));
}

#[test]
fn shared_mysql_draft_preserves_checks_options_and_table_comment() {
    use crate::design::{DesignCheck, DesignField, TableOptions};
    let mut draft = DesignDraft {
        fields: columns()
            .into_iter()
            .map(|column| DesignField {
                original: None,
                column,
            })
            .collect(),
        options: TableOptions {
            engine: "InnoDB".into(),
            charset: "utf8mb4".into(),
            collation: "utf8mb4_bin".into(),
        },
        comment: "customer's order".into(),
        checks: vec![DesignCheck {
            original: None,
            name: "valid_customer".into(),
            expression: "customer_id > 0".into(),
        }],
        ..Default::default()
    };
    let sql = build_create_design("mysql", &object(), &draft, &[foreign_key()]).unwrap();
    assert!(sql.contains("CONSTRAINT `valid_customer` CHECK (customer_id > 0)"));
    assert!(sql.contains("ENGINE=InnoDB DEFAULT CHARACTER SET utf8mb4 COLLATE=utf8mb4_bin COMMENT='customer''s order'"));
    draft.options.engine = "MyISAM".into();
    assert!(build_create_design("mysql", &object(), &draft, &[foreign_key()]).is_err());
}
