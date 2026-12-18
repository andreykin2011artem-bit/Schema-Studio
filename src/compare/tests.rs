use super::*;
use crate::{generate, models};
use std::{fs, path::PathBuf};

fn temp() -> PathBuf {
    let dir = PathBuf::from(format!("target/test-data/compare-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn compare_names_not_order() {
    let a = demo();
    let mut b = a.clone();
    b.tables.swap(0, 1);
    for l in &mut b.links {
        l.name.push_str("_changed");
        for id in [&mut l.from, &mut l.to] {
            if *id < 2 {
                *id = 1 - *id;
            }
        }
    }
    b.tables[0].columns[2].ty = "character varying".into();
    assert!(diff(&a, &b).unwrap().changes.is_empty());
    b.tables[0].columns[2].ty = "varchar(10)".into();
    let mut plan = diff(&a, &b).unwrap();
    assert_eq!(plan.changes.len(), 1);
    assert!(!plan.changes[0].selected);
    plan.changes[0].selected = true;
    assert!(migration(&plan.changes, 0).contains("ALTER COLUMN \"status\" TYPE varchar(10)"));
    assert!(migration(&plan.changes, 1).contains("migrations.RunSQL"));
    assert!(migration(&plan.changes, 2).contains("exec_driver_sql"));
}

#[test]
fn destructive_and_unknown_disabled() {
    let a = demo();
    let mut b = a.clone();
    b.tables[0].columns.pop();
    b.tables[0].columns[1].ty = "text; DROP TABLE products".into();
    b.links.pop();
    let mut plan = diff(&a, &b).unwrap();
    assert!(migration(&plan.changes, 0).is_empty());
    for c in &mut plan.changes {
        c.selected = true;
    }
    let sql = migration(&plan.changes, 0);
    assert!(
        sql.contains("DROP COLUMN")
            && sql.contains("DROP CONSTRAINT")
            && !sql.contains("DROP TABLE")
    );
    b.dialect = "sqlite".into();
    assert!(
        diff(&a, &b)
            .unwrap()
            .changes
            .iter()
            .all(|c| c.sql.is_empty())
    );
}

#[test]
fn new_tables_before_foreign_keys() {
    let empty = Model::default();
    let a = demo();
    let plan = diff(&empty, &a).unwrap();
    let sql = migration(&plan.changes, 0);
    assert_eq!(sql.matches("CREATE TABLE").count(), 6);
    assert_eq!(sql.matches("ADD FOREIGN KEY").count(), 5);
    assert!(sql.rfind("CREATE TABLE").unwrap() < sql.find("ADD FOREIGN KEY").unwrap());
    let plan = diff(&a, &empty).unwrap();
    assert!(migration(&plan.changes, 0).is_empty());
    assert_eq!(plan.graph.tables.len(), 6);
}

#[test]
fn code_round_trip() {
    let mut a = demo();
    for t in &mut a.tables {
        for c in &mut t.columns {
            if c.ty == "numeric" {
                c.ty = "numeric(12,2)".into();
            }
        }
    }
    for (file, code) in [
        ("django.py", generate::python(&a, true, None)),
        ("sa.py", generate::python(&a, false, None)),
        ("schema.prisma", generate::prisma::render(&a, None)),
    ] {
        let path = temp().join(file);
        fs::write(&path, code).unwrap();
        let parsed = models::load(&path).unwrap();
        let plan = diff(&a, &parsed.model).unwrap();
        assert!(
            plan.changes.is_empty(),
            "{file}: {:?} {:?}",
            parsed.warnings,
            plan.changes.iter().map(|c| &c.text).collect::<Vec<_>>()
        );
    }
}

#[test]
fn parse_folder_without_running_code() {
    let dir = temp().join("project");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("a.py"),
        r#"raise RuntimeError("never run this")
class User(Base):
    __tablename__ = "users"
    id: Mapped[int] = mapped_column(primary_key=True)
    name: Mapped[str | None] = mapped_column(String(60))
"#,
    )
    .unwrap();
    fs::write(
        dir.join("b.py"),
        r#"class Note(Base):
    __tablename__ = "notes"
    id = Column(Integer, primary_key=True)
    owner = Column(ForeignKey("users.id"), nullable=False)
"#,
    )
    .unwrap();
    let parsed = models::load(&dir).unwrap();
    assert_eq!(parsed.model.tables.len(), 2);
    assert_eq!(parsed.model.links.len(), 1);
    assert_eq!(parsed.model.tables[0].columns[1].ty, "varchar(60)");
    assert!(!parsed.model.tables[0].columns[1].required);
    assert_eq!(parsed.model.tables[1].columns[1].ty, "integer");
}

#[test]
fn example_changes() {
    let source = demo();
    let result = models::load(std::path::Path::new("examples/shop_v2.py")).unwrap();
    let plan = diff(&source, &result.model).unwrap();
    assert_eq!(
        plan.changes.len(),
        6,
        "{:?}",
        plan.changes.iter().map(|c| &c.text).collect::<Vec<_>>()
    );
    let code = migration(&plan.changes, 0);
    assert!(
        code.contains("delivery_date")
            && code.contains("phone")
            && code.contains("deliveries")
            && code.contains("FOREIGN KEY")
    );
    assert!(!code.contains("DROP ") && !code.contains("ALTER COLUMN"));
    for (i, file) in [(1, "django_change.py"), (2, "alembic_change.py")] {
        fs::write(temp().join(file), migration(&plan.changes, i)).unwrap();
    }
}

#[test]
fn native_import_preserves_column_names_and_keys() {
    let path = temp().join("mapped.prisma");
    fs::write(
        &path,
        r#"
model Customer {
  id String @id @db.Uuid @default(uuid(7)) @map("customer_id")
  orders Order[]
  @@map("customers")
  @@schema("store")
}
model Order {
  id Int @id @default(autoincrement())
  customerId String @db.Uuid @map("buyer_id")
  price Decimal? @db.Decimal(12, 2)
  customer Customer @relation(
    fields: [customerId],
    references: [id]
  )
  @@schema("store")
}"#,
    )
    .unwrap();
    let result = models::load(&path).unwrap();
    let m = result.model;
    assert_eq!(m.tables[0].label(), "store.customers");
    assert!(m.tables[0].columns[0].uuid_default == UuidDefault::V7);
    assert_eq!(m.tables[1].columns[1].name, "buyer_id");
    assert_eq!(m.tables[1].columns[2].ty, "numeric(12,2)");
    assert!(!m.tables[1].columns[2].required);
    assert_eq!(m.links.len(), 1, "{:?}", result.warnings);
    let path = temp().join("mapped.py");
    fs::write(
        &path,
        r#"
class Buyer(models.Model):
    id = models.UUIDField(primary_key=True, default=uuid.uuid4)
    class Meta:
        db_table = '"store"."buyers"'
        db_table_comment = 'Клиенты'

class Purchase(models.Model):
    id = models.BigAutoField(primary_key=True)
    buyer = models.ForeignKey(
        'store.Buyer', on_delete=models.DO_NOTHING, db_column='buyer_key'
    )
    label = models.CharField(max_length=50, db_comment='Текст', null=True)
    class Meta:
        db_table = 'purchases'
"#,
    )
    .unwrap();
    let m = models::load(&path).unwrap().model;
    assert_eq!(m.tables[0].comment, "Клиенты");
    assert_eq!(m.tables[0].label(), "store.buyers");
    assert_eq!(m.tables[1].columns[1].name, "buyer_key");
    assert_eq!(m.tables[1].columns[1].ty, "uuid");
    assert_eq!(m.tables[1].columns[2].comment, "Текст");
    assert_eq!(m.links.len(), 1);
}
