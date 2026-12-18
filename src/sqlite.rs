use crate::db::{Column, Link, Model, Table};
use rusqlite::{Connection, OpenFlags};
use std::{collections::HashMap, path::Path};

pub fn load(path: &Path) -> Result<Model, String> {
    if !path.is_file() {
        return Err("Выберите существующий файл SQLite".into());
    }
    let m = read(path).map_err(|e| format!("Ошибка чтения SQLite: {e}"))?;
    crate::exchange::validate(&m)?;
    Ok(m)
}
fn read(path: &Path) -> rusqlite::Result<Model> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; BEGIN")?;
    let mut m = Model {
        dialect: "sqlite".into(),
        ..Default::default()
    };
    let mut ids = HashMap::new();
    let mut keys = Vec::new();
    let mut tables=db.prepare("SELECT name FROM pragma_table_list WHERE schema='main' AND type IN ('table','virtual') AND name NOT GLOB 'sqlite_*' ORDER BY name")?;
    let mut fields=db.prepare("SELECT name,type,[notnull],pk FROM pragma_table_xinfo(?1,'main') WHERE hidden!=1 ORDER BY cid")?;
    for name in tables.query_map([], |r| r.get::<_, String>(0))? {
        let name = name?;
        let mut columns = Vec::new();
        let mut pk = Vec::new();
        let mut rows = fields.query([&name])?;
        while let Some(row) = rows.next()? {
            let n: usize = row.get(3)?;
            let ty: String = row.get(1)?;
            if n != 0 {
                pk.push((n, columns.len()));
            }
            columns.push(Column {
                name: row.get(0)?,
                ty: if ty.is_empty() { "untyped".into() } else { ty },
                required: row.get(2)?,
                pk: n != 0,
                ..Default::default()
            });
        }
        pk.sort_unstable();
        keys.push(pk);
        ids.insert(name.to_ascii_lowercase(), m.tables.len());
        m.tables.push(Table {
            schema: "main".into(),
            name,
            columns,
            comment: String::new(),
        });
    }
    let mut foreign = db.prepare(
        "SELECT id,seq,[table],[from],[to] FROM pragma_foreign_key_list(?1,'main') ORDER BY id,seq",
    )?;
    for from in 0..m.tables.len() {
        let mut rows = foreign.query([&m.tables[from].name])?;
        while let Some(row) = rows.next()? {
            let name: String = row.get(2)?;
            let src: String = row.get(3)?;
            let Some(col) = m.tables[from]
                .columns
                .iter()
                .position(|c| c.name.eq_ignore_ascii_case(&src))
            else {
                continue;
            };
            m.tables[from].columns[col].fk = true;
            let Some(&to) = ids.get(&name.to_ascii_lowercase()) else {
                continue;
            };
            let target = match row.get::<_, Option<String>>(4)? {
                Some(s) => m.tables[to]
                    .columns
                    .iter()
                    .position(|c| c.name.eq_ignore_ascii_case(&s)),
                None => keys[to].get(row.get::<_, usize>(1)?).map(|k| k.1),
            };
            if let Some(target) = target {
                let id: usize = row.get(0)?;
                m.links.push(Link {
                    from,
                    col,
                    to,
                    target,
                    name: format!("fk_{from}_{id}"),
                });
            }
        }
    }
    Ok(m)
}
#[test]
fn native_read_only() {
    let path = std::env::temp_dir().join(format!("База-{}.db", std::process::id()));
    assert!(load(&path).is_err());
    assert!(!path.exists());
    let db = Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE parent (a int,b int,primary key(b,a)); CREATE TABLE child (id integer primary key,a,b, foreign key(a,b) references parent);").unwrap();
    drop(db);
    let old = std::fs::read(&path).unwrap();
    let m = load(&path).unwrap();
    assert_eq!(m.tables.len(), 2);
    assert_eq!(m.links.len(), 2);
    assert_eq!(m.links[0].target, 1);
    assert_eq!(m.links[1].target, 0);
    assert_eq!(std::fs::read(&path).unwrap(), old);
    std::fs::remove_file(path).unwrap();
}
