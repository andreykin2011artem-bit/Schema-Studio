use crate::{db::*, generate::*};
#[test]
fn validate_sql() {
    let mut m = demo();
    m.tables[0].name = "odd\"; SELECT 1;--".into();
    assert!(sql(&m).unwrap().contains("\"odd\"\"; SELECT 1;--\""));
    m.tables[0].columns[1].ty = "text); SELECT 1;--".into();
    assert!(sql(&m).is_err());
    m.tables[0].columns[1].ty = "varchar(55)".into();
    m.tables[0].columns[1].name = "id".into();
    assert!(sql(&m).is_err());
}
#[test]
fn roundtrip_project() {
    let m = demo();
    let new: Model = serde_json::from_slice(&serde_json::to_vec(&m).unwrap()).unwrap();
    assert_eq!(sql(&m).unwrap(), sql(&new).unwrap());
    assert!(python(&m, true, None).contains("ForeignKey("));
    assert!(python(&m, false, None).contains("sa.Identity()"));
}
#[test]
fn uuid_options() {
    let m: Column =
        serde_json::from_str(r#"{"name":"id","ty":"uuid","pk":true,"fk":false,"required":true}"#)
            .unwrap();
    assert!(m.uuid_default == UuidDefault::Manual);
    let mut model = demo();
    model.tables[0].columns[0] = m;
    model.tables[1].columns[1].ty = "uuid".into();
    for django in [true, false] {
        assert!(!python(&model, django, None).contains("default=uuid"));
        let out = python(&model, django, Some(UuidDefault::V7));
        assert_eq!(out.matches("default=uuid7").count(), 1);
        assert!(out.contains("from uuid6 import uuid7"));
        assert!(!out.contains("uuid7()"));
    }
}
#[test]
#[ignore = "requires disposable local PostgreSQL cluster and creates a test database"]
fn create_and_export() {
    let mode = std::env::var("PGMAP_TEST_MODE").unwrap_or_default();
    let server = mode == "server";
    let login = Login {
        host: "127.0.0.1".into(),
        port: if server { "56350" } else { "56349" }.into(),
        password: if server {
            std::env::var("PGMAP_TEST_PASSWORD").unwrap()
        } else {
            String::new()
        },
        tls: false,
        ..Default::default()
    };
    let mut design = demo();
    design.tables[0].comment = "Покупатели магазина".into();
    design.tables[0].columns[0].comment = "Ключ клиента 'ID'".into();
    let versions = match mode.as_str() {
        "server" => [UuidDefault::DbV4, UuidDefault::DbV7],
        "native" => [UuidDefault::DbV4, UuidDefault::NativeV7],
        _ => [UuidDefault::V4, UuidDefault::V7],
    };
    for (i, v) in versions.into_iter().enumerate() {
        let id = &mut design.tables[i].columns[0];
        id.ty = "uuid".into();
        id.identity = false;
        id.uuid_default = v;
        for l in design.links.iter().filter(|l| l.to == i) {
            design.tables[l.from].columns[l.col].ty = "uuid".into();
        }
    }
    design.tables[1].columns[4].ty = "numeric(12,2)".into();
    design.tables[0].columns[1].ty = "varchar(80)".into();
    design.tables[0].columns.push(Column {
        name: "class".into(),
        ty: "jsonb".into(),
        ..Default::default()
    });
    let name = std::env::var("PGMAP_TEST_DATABASE").unwrap();
    assert!(name.starts_with("pgmap_test_"));
    if !server {
        let mut bad = design.clone();
        bad.tables[1].columns[0].uuid_default = UuidDefault::DbV7;
        assert!(
            create(login.clone(), &name, &bad)
                .err()
                .unwrap()
                .contains("PostgreSQL 18+")
        );
    }
    let m = create(login.clone(), &name, &design).unwrap();
    if let Ok(path) = std::env::var("STUDIO_TEST_NODE") {
        let out = crate::plugins::run(None, &design).unwrap();
        std::fs::write(path, &out.files[0].content).unwrap();
    }
    if let Ok(dump) = std::env::var("PGMAP_TEST_DUMP") {
        let sql = std::process::Command::new(dump)
            .args([
                "--schema-only",
                "--no-owner",
                "--no-privileges",
                "-E",
                "UTF8",
                "-h",
                "127.0.0.1",
                "-p",
                &login.port,
                "-U",
                "postgres",
                &name,
            ])
            .output()
            .unwrap();
        assert!(sql.status.success());
        let (parsed, _) = crate::ddl::parse(std::str::from_utf8(&sql.stdout).unwrap()).unwrap();
        assert_eq!(parsed.tables.len(), 6);
        assert_eq!(parsed.links.len(), 5);
        assert_eq!(
            parsed
                .tables
                .iter()
                .flat_map(|t| &t.columns)
                .filter(|c| c.identity)
                .count(),
            4
        );
        assert!(
            parsed
                .tables
                .iter()
                .any(|t| t.comment == "Покупатели магазина")
        );
    }
    let customers = m.tables.iter().find(|t| t.name == "customers").unwrap();
    assert_eq!(customers.comment, design.tables[0].comment);
    assert_eq!(
        customers.columns[0].comment,
        design.tables[0].columns[0].comment
    );
    for (i, v) in versions.iter().enumerate() {
        let table = m
            .tables
            .iter()
            .find(|t| t.name == design.tables[i].name)
            .unwrap();
        assert_eq!(table.columns[0].uuid_default.server(), v.server());
    }
    assert_eq!(m.links.len(), 5);
    assert_eq!(m.tables.len(), 6);
    assert!(create(login, &name, &design).is_err());
    let dir = std::env::var_os("STUDIO_TEST_MODELS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("target/test-data/models"));
    std::fs::create_dir_all(&dir).unwrap();
    for (filename, django) in [("models.py", true), ("sa_models.py", false)] {
        std::fs::write(
            dir.join(filename),
            python(if server { &m } else { &design }, django, None),
        )
        .unwrap();
    }
}
