use postgres::{Config, NoTls, config::SslMode};
use postgres_native_tls::MakeTlsConnector;
use std::{collections::HashMap, time::Duration};

use serde::{Deserialize, Serialize};
#[derive(Clone, Serialize, Deserialize)]
pub struct Login {
    #[serde(default)]
    pub sqlite: bool,
    #[serde(default)]
    pub adapter: Option<std::path::PathBuf>,
    #[serde(default)]
    pub auth_source: String,
    #[serde(skip)]
    pub sample: bool,
    pub host: String,
    pub port: String,
    pub database: String,
    pub user: String,
    pub password: String,
    pub tls: bool,
}
impl Default for Login {
    fn default() -> Self {
        Self {
            host: "localhost".into(),
            sqlite: false,
            adapter: None,
            auth_source: "admin".into(),
            sample: false,
            port: "5432".into(),
            database: "postgres".into(),
            user: "postgres".into(),
            password: String::new(),
            tls: true,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UuidDefault {
    #[default]
    Manual,
    V4,
    V7,
    NativeV7,
    DbV4,
    DbV7,
}
impl UuidDefault {
    pub const OPTIONS: [Self; 6] = [
        Self::Manual,
        Self::V4,
        Self::V7,
        Self::NativeV7,
        Self::DbV4,
        Self::DbV7,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "Вручную",
            Self::V4 => "Python · v4",
            Self::V7 => "uuid6 · v7",
            Self::NativeV7 => "Python · v7",
            Self::DbV4 => "БД · v4",
            Self::DbV7 => "БД · v7",
        }
    }
    pub fn detail(self) -> &'static str {
        match self {
            Self::Manual => "Вручную · без генератора",
            Self::V4 => "Python · UUIDv4 · uuid.uuid4",
            Self::V7 => "Python · UUIDv7 · пакет uuid6",
            Self::NativeV7 => "Python 3.14+ · UUIDv7 · uuid.uuid7",
            Self::DbV4 => "PostgreSQL 13+ · UUIDv4 · gen_random_uuid()",
            Self::DbV7 => "PostgreSQL 18+ · UUIDv7 · uuidv7()",
        }
    }
    pub fn server(self) -> Option<(&'static str, i32)> {
        match self {
            Self::DbV4 => Some(("gen_random_uuid", 13)),
            Self::DbV7 => Some(("uuidv7", 18)),
            _ => None,
        }
    }
    fn detected(expr: Option<&str>) -> Self {
        match expr {
            Some("gen_random_uuid()" | "uuidv4()") => Self::DbV4,
            Some("uuidv7()") => Self::DbV7,
            _ => Self::Manual,
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Column {
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub uuid_default: UuidDefault,
    #[serde(default)]
    pub identity: bool,
    pub name: String,
    pub ty: String,
    pub pk: bool,
    pub fk: bool,
    pub required: bool,
}
impl Column {
    pub fn generator(&self, override_pk: Option<UuidDefault>) -> UuidDefault {
        if self.fk || !self.ty.trim().eq_ignore_ascii_case("uuid") {
            return UuidDefault::Manual;
        }
        if self.pk {
            override_pk.unwrap_or(self.uuid_default)
        } else {
            self.uuid_default
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Table {
    #[serde(default)]
    pub comment: String,
    pub schema: String,
    pub name: String,
    pub columns: Vec<Column>,
}
impl Table {
    pub fn label(&self) -> String {
        format!("{}.{}", self.schema, self.name)
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Link {
    pub from: usize,
    pub col: usize,
    pub to: usize,
    pub target: usize,
    pub name: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Model {
    #[serde(default = "postgres_dialect")]
    pub dialect: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub positions: Vec<[f32; 2]>,
    pub tables: Vec<Table>,
    pub links: Vec<Link>,
}
fn postgres_dialect() -> String {
    "postgresql".into()
}
impl Default for Model {
    fn default() -> Self {
        Self {
            dialect: postgres_dialect(),
            positions: vec![],
            tables: vec![],
            links: vec![],
        }
    }
}
type Error = Box<dyn std::error::Error + Send + Sync>;
pub fn load(login: Login) -> Result<Model, String> {
    read(login).map_err(|e| {
        let mut msg = e.to_string();
        let mut source = e.source();
        while let Some(reason) = source {
            msg.push_str(&format!(" — {reason}"));
            source = reason.source();
        }
        msg
    })
}
fn connect(login: Login) -> Result<postgres::Client, Error> {
    let mut cfg = Config::new();
    cfg.host(login.host.trim())
        .port(login.port.trim().parse()?)
        .dbname(&login.database)
        .user(&login.user)
        .application_name("Schema Studio")
        .connect_timeout(Duration::from_secs(7));
    if !login.password.is_empty() {
        cfg.password(login.password);
    }
    let client = if login.tls {
        cfg.ssl_mode(SslMode::Require)
            .connect(MakeTlsConnector::new(native_tls::TlsConnector::new()?))?
    } else {
        cfg.ssl_mode(SslMode::Disable).connect(NoTls)?
    };
    Ok(client)
}
fn read(login: Login) -> Result<Model, Error> {
    let mut client = connect(login)?;
    let mut tx = client
        .build_transaction()
        .read_only(true)
        .isolation_level(postgres::IsolationLevel::RepeatableRead)
        .start()?;
    tx.batch_execute("SET LOCAL statement_timeout='25s'; SET LOCAL search_path=pg_catalog")?;
    let mut tables = Vec::<Table>::new();
    let mut ids = HashMap::<u32, usize>::new();
    let mut cols = HashMap::new();
    for row in tx.query("
 SELECT c.oid,n.nspname,c.relname,a.attnum,a.attname,format_type(a.atttypid,a.atttypmod),a.attnotnull,
 EXISTS(SELECT FROM pg_constraint p WHERE p.conrelid=c.oid AND p.contype='p' AND a.attnum=ANY(p.conkey)),
 a.attidentity <> '' OR COALESCE(pg_get_expr(d.adbin,d.adrelid) LIKE 'nextval(%',false),
 CASE WHEN a.atttypid='uuid'::regtype THEN pg_get_expr(d.adbin,d.adrelid) END,
 COALESCE(obj_description(c.oid,'pg_class'),''), COALESCE(col_description(c.oid,a.attnum),'')
 FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace
 LEFT JOIN pg_attribute a ON a.attrelid=c.oid AND a.attnum>0 AND NOT a.attisdropped
 LEFT JOIN pg_attrdef d ON d.adrelid=c.oid AND d.adnum=a.attnum
 WHERE c.relkind IN ('r','p','f') AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
 AND has_schema_privilege(n.oid,'USAGE')
 AND (has_table_privilege(c.oid,'SELECT,INSERT,UPDATE,DELETE,REFERENCES,TRIGGER,TRUNCATE')
 OR has_any_column_privilege(c.oid,'SELECT,INSERT,UPDATE,REFERENCES'))
 ORDER BY n.nspname,c.relname,a.attnum",&[])?{
 let oid:u32=row.get(0);
 let i=*ids.entry(oid).or_insert_with(||{
 tables.push(Table{schema:row.get(1),name:row.get(2),columns:vec![],comment:row.get(10)});tables.len()-1});
 if let Some(num)=row.get::<_,Option<i16>>(3){
 let fields=&mut tables[i].columns;
 cols.insert((oid,num),(i,fields.len()));
 fields.push(Column{name:row.get(4),ty:row.get(5),required:row.get(6),pk:row.get(7),fk:false,identity:row.get(8),uuid_default:UuidDefault::detected(row.get(9)),comment:row.get(11)});
 }
 }
    let mut links = vec![];
    for row in tx.query(
        "
 SELECT conrelid,conkey[i],confrelid,confkey[i],conname FROM pg_constraint
 CROSS JOIN LATERAL generate_subscripts(conkey,1) AS s(i) WHERE contype='f' ORDER BY oid,i",
        &[],
    )? {
        if let Some(&(from, col)) = cols.get(&(row.get(0), row.get(1))) {
            tables[from].columns[col].fk = true;
            if let Some(&(to, target)) = cols.get(&(row.get(2), row.get(3))) {
                links.push(Link {
                    from,
                    col,
                    to,
                    target,
                    name: row.get(4),
                });
            }
        }
    }
    tx.commit()?;
    Ok(Model {
        dialect: postgres_dialect(),
        tables,
        links,
        positions: Vec::new(),
    })
}

pub fn create(mut login: Login, name: &str, model: &Model) -> Result<Model, String> {
    if login.sqlite || login.adapter.is_some() || model.dialect != "postgresql" {
        return Err("Создание базы доступно только для PostgreSQL".into());
    }
    use crate::generate::{quote, sql, valid};
    if !valid(name) || name.trim() != name {
        return Err("Введите имя новой базы (до 63 байт)".into());
    }
    let ddl = sql(model)?;
    let mut admin =
        connect(login.clone()).map_err(|e| format!("Подключение: {e} — {:?}", e.source()))?;
    if let Some((func, min)) = model
        .tables
        .iter()
        .flat_map(|t| &t.columns)
        .filter_map(|c| c.generator(None).server())
        .max_by_key(|x| x.1)
    {
        let version = admin
            .query_one("SELECT current_setting('server_version_num')::int", &[])
            .map_err(|e| e.to_string())?
            .get::<_, i32>(0)
            / 10000;
        if version < min {
            return Err(format!(
                "База не создана. Для {func}() нужен PostgreSQL {min}+, подключён {version}. Выберите генерацию в Python."
            ));
        }
    }
    admin
        .batch_execute(&format!(
            "CREATE DATABASE {} TEMPLATE template0",
            quote(name)
        ))
        .map_err(|e| {
            format!(
                "База не создана: {}",
                e.as_db_error()
                    .map(|d| d.message().to_owned())
                    .unwrap_or_else(|| e.to_string())
            )
        })?;
    login.database = name.to_owned();
    let apply = || -> Result<(), Error> {
        let mut client = connect(login.clone())?;
        let mut tx = client.transaction()?;
        tx.batch_execute("SET LOCAL search_path=pg_catalog; SET LOCAL standard_conforming_strings=on; SET LOCAL statement_timeout='60s'")?;
        tx.batch_execute(&ddl)?;
        tx.commit()?;
        Ok(())
    };
    apply().map_err(|e| {
        format!(
            "База {name} уже создана. Ошибка создания таблиц: {e} — {}",
            e.source().map(|s| s.to_string()).unwrap_or_default()
        )
    })?;
    load(login).map_err(|e| format!("База и таблицы созданы. Ошибка чтения: {e}"))
}
pub fn demo() -> Model {
    let mut tables = vec![];
    for (name, fields) in [
        ("customers", "id:bigint name:text email:text city:text"),
        (
            "orders",
            "id:bigint customer_id:bigint status:varchar created_at:timestamptz total:numeric",
        ),
        (
            "order_items",
            "id:bigint order_id:bigint product_id:bigint quantity:integer",
        ),
        (
            "payments",
            "id:bigint order_id:bigint amount:numeric paid_at:timestamptz",
        ),
        ("products", "id:bigint sku:varchar title:text price:numeric"),
        (
            "inventory",
            "id:bigint product_id:bigint location:text stock:integer",
        ),
    ] {
        tables.push(Table {
            comment: String::new(),
            schema: "shop".into(),
            name: name.into(),
            columns: fields
                .split_whitespace()
                .map(|s| {
                    let (name, ty) = s.split_once(':').unwrap();
                    Column {
                        comment: String::new(),
                        identity: name == "id",
                        uuid_default: UuidDefault::Manual,
                        name: name.into(),
                        ty: ty.into(),
                        pk: name == "id",
                        fk: name.ends_with("_id"),
                        required: name != "paid_at",
                    }
                })
                .collect(),
        });
    }
    let links = [(1, 1, 0), (2, 1, 1), (2, 2, 4), (3, 1, 1), (5, 1, 4)]
        .into_iter()
        .map(|(from, col, to)| Link {
            from,
            col,
            to,
            target: 0,
            name: format!(
                "{}_{}_fkey",
                tables[from].name, tables[from].columns[col].name
            ),
        })
        .collect();
    Model {
        dialect: postgres_dialect(),
        tables,
        links,
        positions: Vec::new(),
    }
}

#[test]
#[ignore = "requires disposable PostgreSQL fixture"]
fn postgres_fixture() {
    let m = load(Login {
        host: "127.0.0.1".into(),
        port: "56349".into(),
        tls: false,
        ..Default::default()
    })
    .unwrap();
    assert_eq!(m.tables.len(), 3);
    assert_eq!(m.links.len(), 3);
    assert_eq!(
        m.tables
            .iter()
            .flat_map(|t| &t.columns)
            .filter(|c| c.pk)
            .count(),
        3
    );
    assert!(m.links.iter().any(|l| l.from == l.to));
    for l in m.links.iter().filter(|l| l.from != l.to) {
        assert_eq!(
            m.tables[l.from].columns[l.col].name,
            m.tables[l.to].columns[l.target].name
        );
    }
}

#[test]
#[ignore = "isolated PostgreSQL fixture on port 56349"]
fn migration_round_trip() {
    use crate::compare::{diff, migration};
    let name = format!("{}_changes", std::env::var("PGMAP_TEST_DATABASE").unwrap());
    assert!(name.starts_with("pgmap_test_"));
    let mut login = Login {
        host: "127.0.0.1".into(),
        port: "56349".into(),
        tls: false,
        ..Default::default()
    };
    let old = create(login.clone(), &name, &demo()).unwrap();
    login.database = name;
    let mut target = old.clone();
    let customers = target
        .tables
        .iter()
        .position(|t| t.name == "customers")
        .unwrap();
    let t = &mut target.tables[customers];
    t.comment = "Покупатели 'проверка' \\;".into();
    t.columns[1].ty = "varchar(80)".into();
    t.columns[1].required = false;
    t.columns.pop();
    t.columns.push(Column {
        name: "say\"hello".into(),
        ty: "uuid".into(),
        uuid_default: UuidDefault::DbV4,
        comment: "Номер".into(),
        ..Default::default()
    });
    let id = target.tables.len();
    target.tables.push(Table {
        schema: "crm".into(),
        name: "notes".into(),
        comment: "Текст".into(),
        columns: vec![
            Column {
                name: "id".into(),
                ty: "integer".into(),
                pk: true,
                required: true,
                identity: true,
                ..Default::default()
            },
            Column {
                name: "owner".into(),
                ty: "bigint".into(),
                fk: true,
                ..Default::default()
            },
        ],
    });
    target.links.push(Link {
        from: id,
        col: 1,
        to: customers,
        target: 0,
        name: "notes_owner_fkey".into(),
    });
    let mut plan = diff(&old, &target).unwrap();
    for c in &mut plan.changes {
        c.selected = true;
    }
    let mut connection = connect(login.clone()).unwrap();
    connection
        .batch_execute(&migration(&plan.changes, 0))
        .unwrap();
    let actual = load(login.clone()).unwrap();
    let remaining = diff(&actual, &target).unwrap();
    assert!(
        remaining.changes.is_empty(),
        "{:?}",
        remaining
            .changes
            .iter()
            .map(|c| &c.text)
            .collect::<Vec<_>>()
    );
    let mut back = diff(&actual, &old).unwrap();
    for c in &mut back.changes {
        c.selected = true;
    }
    connection
        .batch_execute(&migration(&back.changes, 0))
        .unwrap();
    assert!(
        diff(&load(login).unwrap(), &old)
            .unwrap()
            .changes
            .is_empty()
    );
}
