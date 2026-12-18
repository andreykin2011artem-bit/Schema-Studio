use super::*;
use crate::db::{Login, demo};
#[test]
fn protocol() {
    let data = request(&demo()).unwrap();
    let text = String::from_utf8(data).unwrap();
    assert!(!text.contains("password") && !text.contains("profiles"));
    for name in ["../app.js", "C:/file", "CON.txt", "a\\b", "test."] {
        let data = serde_json::json!({"files":[{"name":name,"content":"bad"}]});
        assert!(parse(&serde_json::to_vec(&data).unwrap()).is_err());
    }
    let data =
        br#"{"files":[{"name":"data.ts","content":"ok"},{"name":"types.ts","content":"more"}]}"#;
    let out = parse(data).unwrap();
    assert_eq!(out.files.len(), 2);
    assert!(save(&out).unwrap().join("types.ts").is_file());
}
#[test]
#[ignore = "needs Node.js"]
fn node_plugins() {
    let m = demo();
    let built = run(None, &m).unwrap();
    let external = run(Some(Path::new("plugins/sequelize/plugin.json")), &m).unwrap();
    assert_eq!(built.files[0].content, external.files[0].content);
    assert!(built.files[0].content.contains("belongsTo"));
    let example = run(Some(Path::new("plugins/typescript/plugin.json")), &m).unwrap();
    assert_eq!(example.files.len(), 6);
    let data=serde_json::to_vec(&serde_json::json!({"apiVersion":1,"operation":"migrate","dialect":"postgresql","before":m,"after":m,"statements":["SELECT 1;"]})).unwrap();
    let report = migrate(Path::new("plugins/migration-report/plugin.json"), data).unwrap();
    assert!(report.files[0].content.contains("SELECT 1;"));
}
#[test]
#[ignore = "requires disposable local MySQL and MongoDB containers"]
fn adapters() {
    let user = std::env::var("STUDIO_TEST_USER").unwrap();
    let password = std::env::var("STUDIO_TEST_PASSWORD").unwrap();
    let mut l = Login {
        adapter: Some("plugins/mysql/plugin.json".into()),
        host: "127.0.0.1".into(),
        database: "studio_demo".into(),
        user: user.clone(),
        password: password.clone(),
        port: "56351".into(),
        tls: false,
        ..Default::default()
    };
    let m = connect(&l).unwrap();
    assert_eq!(m.dialect, "mysql");
    assert_eq!(m.tables.len(), 2);
    assert_eq!(m.links.len(), 1);
    assert!(m.tables.iter().any(|t| t.comment == "customers table"));
    assert!(
        m.tables
            .iter()
            .any(|t| t.columns.iter().any(|c| c.comment == "customer name"))
    );
    l.adapter = Some("plugins/mongodb/plugin.json".into());
    l.port = "56352".into();
    let m = connect(&l).unwrap();
    assert_eq!(m.dialect, "mongodb");
    assert_eq!(m.tables.len(), 2);
    assert!(
        m.tables
            .iter()
            .any(|t| t.columns.iter().any(|c| c.name == "email" && c.required))
    );
    assert!(
        !m.tables
            .iter()
            .any(|t| t.columns.iter().any(|c| c.name == "price"))
    );
    l.sample = true;
    let m = connect(&l).unwrap();
    assert!(
        m.tables
            .iter()
            .any(|t| t.columns.iter().any(|c| c.name == "price" && c.ty == "int"))
    );
    let text = serde_json::to_string(&m).unwrap();
    assert!(!text.contains("PRIVATE_VALUE") && !text.contains(&password));
}
