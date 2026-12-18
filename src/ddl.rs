use crate::db::{Column, Link, Model, Table, UuidDefault};
use sqlparser::{
    ast::{
        AlterColumnOperation as AC, AlterTableOperation as AT, ColumnOption as CO, CommentObject,
        Ident, ObjectName, Statement, TableConstraint as TC,
    },
    dialect::PostgreSqlDialect,
    parser::Parser,
    tokenizer::{Token, Tokenizer},
};
use std::collections::HashMap;
type Key = (String, String);
fn ident(x: &Ident) -> String {
    if x.quote_style.is_some() {
        x.value.clone()
    } else {
        x.value.to_ascii_lowercase()
    }
}
fn key(parts: &[Ident]) -> Result<Key, String> {
    match parts {
        [t] => Ok(("public".into(), ident(t))),
        [s, t] => Ok((ident(s), ident(t))),
        _ => Err("Ожидается имя таблицы или схема.таблица".into()),
    }
}
fn field(t: &Table, x: &Ident) -> Result<usize, String> {
    let name = ident(x);
    t.columns
        .iter()
        .position(|c| c.name == name)
        .ok_or_else(|| format!("Нет поля {}.{name}", t.label()))
}
fn set_default(c: &mut Column, expr: &str) -> bool {
    let s = expr.to_ascii_lowercase().replace(' ', "");
    let s = s.strip_prefix("pg_catalog.").unwrap_or(&s);
    match s {
        "gen_random_uuid()" | "uuidv4()" => c.uuid_default = UuidDefault::DbV4,
        "uuidv7()" => c.uuid_default = UuidDefault::DbV7,
        _ if s.starts_with("nextval(") => c.identity = true,
        _ => return false,
    }
    true
}
struct Ref {
    from: usize,
    cols: Vec<Ident>,
    dest: ObjectName,
    targets: Vec<Ident>,
    name: Option<Ident>,
}
pub fn parse(input: &str) -> Result<(Model, usize), String> {
    let mut m = Model::default();
    let mut ids = HashMap::new();
    let mut refs = vec![];
    let mut constraints = vec![];
    let mut notes = vec![];
    let mut skipped = 0;
    let dialect = PostgreSqlDialect {};
    let input = input
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.starts_with("\\restrict ") && !l.starts_with("\\unrestrict "))
        .collect::<Vec<_>>()
        .join("\n");
    let tokens = Tokenizer::new(&dialect, &input)
        .tokenize()
        .map_err(|e| e.to_string())?;
    for (n, chunk) in tokens.split(|t| *t == Token::SemiColon).enumerate() {
        let mut words = chunk
            .iter()
            .filter(|t| !matches!(t, Token::Whitespace(_)))
            .take(3)
            .map(|t| t.to_string().to_ascii_uppercase());
        let Some(first) = words.next() else { continue };
        let second = words.next().unwrap_or_default();
        if first == "COPY" {
            return Err("Используйте SQL без данных (pg_dump --schema-only).".into());
        }
        if first == "CREATE" && second == "SCHEMA" {
            continue;
        }
        if !(first == "CREATE"
            && matches!(second.as_str(), "TABLE" | "UNLOGGED" | "TEMPORARY" | "TEMP")
            || first == "ALTER" && second == "TABLE"
            || first == "COMMENT" && second == "ON")
        {
            skipped += 1;
            continue;
        }
        // pg_dump includes SEQUENCE NAME inside IDENTITY options. Keep the
        // identity marker, but omit the sequence's storage and counter settings.
        let mut statement = chunk.to_vec();
        if first == "ALTER" {
            let indexes: Vec<_> = statement
                .iter()
                .enumerate()
                .filter_map(|(i, t)| (!matches!(t, Token::Whitespace(_))).then_some(i))
                .collect();
            if let Some(w)=indexes.windows(5).find(|w|{
                let word=|n:usize,s:&str|matches!(&statement[w[n]],Token::Word(t) if t.quote_style.is_none()&&t.value.eq_ignore_ascii_case(s));
                word(0,"AS")&&word(1,"IDENTITY")&&statement[w[2]]==Token::LParen&&word(3,"SEQUENCE")&&word(4,"NAME")
            }) && let Some(end)=statement[w[2]..].iter().position(|t|*t==Token::RParen){
                statement.drain(w[2]..=w[2]+end);
                skipped+=1;
            }
        }
        let st = Parser::new(&dialect)
            .with_recursion_limit(64)
            .with_tokens(statement)
            .parse_statements()
            .map_err(|e| format!("SQL, команда {}: {e}", n + 1))?;
        for statement in st {
            match statement {
                Statement::CreateTable(t) => {
                    let k = key(&t.name.0)?;
                    let i = m.tables.len();
                    if ids.insert(k.clone(), i).is_some() {
                        return Err(format!("Повторная таблица {}", t.name));
                    }
                    let mut table = Table {
                        schema: k.0,
                        name: k.1,
                        comment: String::new(),
                        columns: vec![],
                    };
                    for col in t.columns {
                        let raw = col.data_type.to_string();
                        let mut c = Column {
                            name: ident(&col.name),
                            ty: raw.clone(),
                            ..Default::default()
                        };
                        let ty = raw.to_lowercase();
                        c.ty = match ty.as_str() {
                            "bigserial" | "serial8" => {
                                c.identity = true;
                                "bigint".into()
                            }
                            "serial" | "serial4" => {
                                c.identity = true;
                                "integer".into()
                            }
                            "smallserial" | "serial2" => {
                                c.identity = true;
                                "smallint".into()
                            }
                            "int" | "int4" => "integer".into(),
                            "int8" => "bigint".into(),
                            "int2" => "smallint".into(),
                            "bool" => "boolean".into(),
                            _ if ty.contains('"') => raw,
                            _ => ty.replace("decimal", "numeric"),
                        };
                        for option in col.options {
                            match option.option {
                                CO::NotNull => c.required = true,
                                CO::Null => {}
                                CO::Unique {
                                    is_primary: true, ..
                                } => c.pk = true,
                                CO::Generated {
                                    generation_expr: None,
                                    ..
                                } => c.identity = true,
                                CO::Default(e) => {
                                    if !set_default(&mut c, &e.to_string()) {
                                        skipped += 1
                                    }
                                }
                                CO::ForeignKey {
                                    foreign_table,
                                    referred_columns,
                                    on_delete,
                                    on_update,
                                    ..
                                } => {
                                    if on_delete.is_some() || on_update.is_some() {
                                        skipped += 1
                                    }
                                    refs.push(Ref {
                                        from: i,
                                        cols: vec![col.name.clone()],
                                        dest: foreign_table,
                                        targets: referred_columns,
                                        name: option.name,
                                    })
                                }
                                _ => skipped += 1,
                            }
                        }
                        c.required |= c.identity || c.pk;
                        table.columns.push(c)
                    }
                    if table.columns.is_empty() {
                        return Err(format!("Нет описания столбцов {}", table.label()));
                    }
                    m.tables.push(table);
                    constraints.extend(t.constraints.into_iter().map(|c| (i, c)));
                }
                Statement::AlterTable {
                    name, operations, ..
                } => {
                    let &i = ids
                        .get(&key(&name.0)?)
                        .ok_or_else(|| format!("Нет CREATE TABLE для {name}"))?;
                    for op in operations {
                        match op {
                            AT::AddConstraint(c) => constraints.push((i, c)),
                            AT::AlterColumn { column_name, op } => {
                                let t = &mut m.tables[i];
                                let j = field(t, &column_name)?;
                                let c = &mut t.columns[j];
                                match op {
                                    AC::SetNotNull => c.required = true,
                                    AC::AddGenerated { .. } => {
                                        c.identity = true;
                                        c.required = true;
                                    }
                                    AC::SetDefault { value } => {
                                        if !set_default(c, &value.to_string()) {
                                            skipped += 1
                                        }
                                    }
                                    _ => skipped += 1,
                                }
                            }
                            _ => skipped += 1,
                        }
                    }
                }
                Statement::Comment {
                    object_type,
                    object_name,
                    comment,
                    ..
                } => notes.push((object_type, object_name.0, comment.unwrap_or_default())),
                _ => skipped += 1,
            }
        }
    }
    if m.tables.is_empty() {
        return Err("В файле нет CREATE TABLE. Выберите SQL со структурой PostgreSQL.".into());
    }
    let mut primary = HashMap::new();
    for (i, con) in constraints {
        match con {
            TC::PrimaryKey { columns, .. } => {
                let mut keys = vec![];
                for id in columns {
                    let j = field(&m.tables[i], &id)?;
                    let c = &mut m.tables[i].columns[j];
                    c.pk = true;
                    c.required = true;
                    keys.push(j);
                }
                primary.insert(i, keys);
            }
            TC::ForeignKey {
                name,
                columns,
                foreign_table,
                referred_columns,
                on_update,
                on_delete,
                ..
            } => {
                if on_update.is_some() || on_delete.is_some() {
                    skipped += 1
                }
                refs.push(Ref {
                    from: i,
                    cols: columns,
                    dest: foreign_table,
                    targets: referred_columns,
                    name,
                })
            }
            _ => skipped += 1,
        }
    }
    for r in refs {
        let from = r.from;
        let Some(&to) = ids.get(&key(&r.dest.0)?) else {
            skipped += 1;
            continue;
        };
        let targets = if r.targets.is_empty() {
            primary.get(&to).cloned().unwrap_or_else(|| {
                m.tables[to]
                    .columns
                    .iter()
                    .enumerate()
                    .filter_map(|(j, c)| c.pk.then_some(j))
                    .collect()
            })
        } else {
            r.targets
                .iter()
                .map(|id| field(&m.tables[to], id))
                .collect::<Result<Vec<_>, _>>()?
        };
        if r.cols.len() != targets.len() {
            return Err(format!("Проверьте ключ таблицы {}", r.dest));
        }
        let name = r
            .name
            .as_ref()
            .map(ident)
            .unwrap_or_else(|| format!("fk_{}_{}", from, m.links.len()));
        for (src, target) in r.cols.iter().zip(targets) {
            let col = field(&m.tables[from], src)?;
            m.tables[from].columns[col].fk = true;
            m.links.push(Link {
                from,
                to,
                col,
                target,
                name: name.clone(),
            });
        }
    }
    for (kind, mut path, text) in notes {
        let col = match kind {
            CommentObject::Column => path.pop(),
            CommentObject::Table => None,
            _ => {
                skipped += 1;
                continue;
            }
        };
        let Some(&i) = ids.get(&key(&path)?) else {
            skipped += 1;
            continue;
        };
        if let Some(col) = col {
            let j = field(&m.tables[i], &col)?;
            m.tables[i].columns[j].comment = text;
        } else {
            m.tables[i].comment = text;
        }
    }
    Ok((m, skipped))
}
