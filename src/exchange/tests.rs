use super::*;
#[test]
fn example_files() {
    for file in ["examples/shop.sql", "examples/shop.pgmap"] {
        let (_, m, skipped) = load(Path::new(file)).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(m.tables.len(), 6);
        assert_eq!(m.links.len(), 5);
        assert!(m.tables[1].comment.contains("Заказы"));
        assert!(m.tables[1].columns[1].comment.contains("Покупатель"));
        assert!(generate::sql(&m).is_ok());
    }
}
use crate::{db, ddl, generate};
#[test]
fn share_roundtrip() {
    let mut m = db::demo();
    m.tables[1].comment = "Заказ 'один';\nещё текст".into();
    m.tables[1].columns[1].comment = "Ссылка на покупателя".into();
    m.positions = vec![[1.25, -2.0]; m.tables.len()];
    let path = std::env::temp_dir().join(format!("Схема-{}.pgmap", std::process::id()));
    save(&path, "Проект", &m).unwrap();
    let bytes = fs::read_to_string(&path).unwrap();
    assert!(!bytes.contains("password") && !bytes.contains("profiles"));
    let (name, mut restored, _) = load(&path).unwrap();
    assert_eq!(name, "Проект");
    assert_eq!(restored.positions, m.positions);
    assert_eq!(
        generate::sql(&restored).unwrap(),
        generate::sql(&m).unwrap()
    );
    restored.links[0].to = usize::MAX;
    assert!(validate(&restored).is_err());
    fs::write(&path, bytes.replace("\"version\": 1", "\"version\": 99")).unwrap();
    assert!(load(&path).is_err());
    fs::remove_file(&path).unwrap();
    let sql = generate::sql(&m).unwrap();
    let (back, skipped) = ddl::parse(&sql).unwrap();
    assert_eq!(skipped, 0);
    assert_eq!(back.links.len(), m.links.len());
    assert_eq!(back.tables[1].comment, m.tables[1].comment);
    assert_eq!(
        back.tables[1].columns[1].comment,
        m.tables[1].columns[1].comment
    );
    assert!(back.tables[0].columns[0].identity);
}
#[test]
fn sql_postgres() {
    let (m,skipped)=ddl::parse(r#"
 CREATE SCHEMA sales;
 CREATE TABLE sales."Clients" (id uuid DEFAULT pg_catalog.uuidv7() PRIMARY KEY);
 CREATE TABLE orders (id BIGSERIAL PRIMARY KEY, buyer uuid NOT NULL REFERENCES sales."Clients"(id), parent bigint REFERENCES orders, amount decimal(10,2));
 COMMENT ON TABLE sales."Clients" IS 'Customers; that''s all';
 COMMENT ON COLUMN orders.amount IS 'Сумма';
 ALTER TABLE ONLY orders ADD CONSTRAINT more FOREIGN KEY (buyer) REFERENCES sales."Clients" (id);
 INSERT INTO orders DEFAULT VALUES;
 DROP TABLE orders;
 "#).unwrap();
    assert_eq!(skipped, 2);
    assert_eq!(m.tables.len(), 2);
    assert_eq!(m.links.len(), 3);
    assert_eq!(m.tables[0].comment, "Customers; that's all");
    assert_eq!(m.tables[1].columns[3].comment, "Сумма");
    assert!(m.tables[0].columns[0].uuid_default == db::UuidDefault::DbV7);
    assert!(m.tables[1].columns[0].identity);
    assert!(
        generate::sql(&m)
            .unwrap()
            .contains("DEFAULT pg_catalog.uuidv7()")
    );
    assert!(ddl::parse("DELETE FROM users;").is_err());
    assert!(ddl::parse("CREATE TABLE broken (").is_err());
}
#[test]
fn compound_and_forward() {
    let (m,_)=ddl::parse("CREATE TABLE child (a int,b int, FOREIGN KEY (a,b) REFERENCES parent(b,a)); CREATE TABLE parent(a int,b int,PRIMARY KEY(b,a));").unwrap();
    assert_eq!(m.links[0].target, 1);
    assert_eq!(m.links[1].target, 0);
    assert!(
        generate::sql(&m)
            .unwrap()
            .contains("FOREIGN KEY (\"a\", \"b\")")
    );
}
