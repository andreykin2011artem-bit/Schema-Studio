use super::*;

type Values<'a> = HashMap<&'a str, Item<'a>>;

fn assignments(body: Item<'_>) -> Vec<(&str, Item<'_>)> {
    body.children()
        .into_iter()
        .filter_map(|s| {
            let a = s.first()?;
            if s.kind() != "expression_statement" || a.kind() != "assignment" {
                return None;
            }
            let name = a.field("left")?;
            (name.kind() == "identifier").then(|| (name.text(), a))
        })
        .collect()
}
fn args(call: Item<'_>) -> (Vec<Item<'_>>, Values<'_>) {
    let mut args = vec![];
    let mut kw = Values::new();
    if let Some(list) = call.field("arguments") {
        for v in list.children() {
            if v.kind() == "keyword_argument" {
                if let (Some(k), Some(val)) = (v.field("name"), v.field("value")) {
                    kw.insert(k.text(), val);
                }
            } else {
                args.push(v);
            }
        }
    }
    (args, kw)
}
fn tag(node: Item<'_>) -> &str {
    let func = node.field("function").unwrap_or(node);
    func.field("attribute").unwrap_or(func).text()
}
fn string(k: &Values<'_>, name: &str) -> Option<String> {
    k.get(name).and_then(|n| n.string())
}
fn yes(k: &Values<'_>, name: &str) -> bool {
    k.get(name).is_some_and(|x| x.text() == "True")
}

fn base(label: &str) -> Option<&'static str> {
    Some(match label {
        "BigIntegerField" | "BigAutoField" | "BigInteger" | "BIGINT" => "bigint",
        "AutoField" | "IntegerField" | "PositiveIntegerField" | "Integer" | "INTEGER" | "int" => {
            "integer"
        }
        "SmallIntegerField" | "SmallAutoField" | "SmallInteger" | "SMALLINT" => "smallint",
        "UUIDField" | "Uuid" | "UUID" => "uuid",
        "TextField" | "Text" | "TEXT" | "str" => "text",
        "CharField" | "EmailField" | "SlugField" | "URLField" | "String" | "VARCHAR" => "varchar",
        "BooleanField" | "Boolean" | "BOOLEAN" | "bool" => "boolean",
        "DateField" | "Date" | "date" => "date",
        "DateTime" | "datetime" | "TIMESTAMP" => "timestamp",
        "DateTimeField" => "timestamptz",
        "Numeric" | "DecimalField" | "Decimal" | "DECIMAL" | "NUMERIC" => "numeric",
        "REAL" => "real",
        "Double" | "Float" | "FloatField" | "float" => "double precision",
        "TimeField" | "Time" | "time" => "time",
        "JSONField" | "JSONB" => "jsonb",
        "JSON" => "json",
        "GenericIPAddressField" | "INET" => "inet",
        "BinaryField" | "LargeBinary" | "bytes" => "bytea",
        _ => return None,
    })
}
fn data_type(expr: Item<'_>) -> Option<String> {
    let ty = base(tag(expr))?;
    let (pos, k) = args(expr);
    let num = |a: &str, b: &str, i: usize| {
        k.get(a)
            .or_else(|| k.get(b))
            .or_else(|| pos.get(i))
            .and_then(|v| v.text().parse::<u32>().ok())
    };
    Some(match ty {
        "varchar" if let Some(n) = num("length", "max_length", 0) => format!("varchar({n})"),
        "numeric"
            if let (Some(p), Some(s)) = (
                num("precision", "max_digits", 0),
                num("scale", "decimal_places", 1),
            ) =>
        {
            format!("numeric({p},{s})")
        }
        "timestamp" if yes(&k, "timezone") => "timestamptz".into(),
        _ => ty.into(),
    })
}
fn generator(k: &Values<'_>) -> UuidDefault {
    if let Some(v) = k.get("server_default").or_else(|| k.get("db_default")) {
        let s = v.text();
        if s.contains("uuidv7") {
            return UuidDefault::DbV7;
        }
        if s.contains("gen_random_uuid") || s.contains("uuidv4") {
            return UuidDefault::DbV4;
        }
    }
    match k.get("default").copied().map(tag) {
        Some("uuid4") => UuidDefault::V4,
        Some("uuid7") => UuidDefault::V7,
        Some("native_uuid7") => UuidDefault::NativeV7,
        _ => UuidDefault::Manual,
    }
}
fn constraint(c: &mut Catalog, i: usize, v: Item<'_>) {
    let (args, _) = args(v);
    let strings = |x: &Item<'_>| {
        x.children()
            .into_iter()
            .filter_map(Item::string)
            .collect::<Vec<_>>()
    };
    if tag(v) == "ForeignKeyConstraint"
        && let [src, dst, ..] = args.as_slice()
    {
        let fields = strings(src);
        let dst = strings(dst);
        if let Some((dest, _)) = dst.first().and_then(|s| s.rsplit_once('.')) {
            let targets = dst
                .iter()
                .filter_map(|s| s.rsplit_once('.').map(|(_, s)| s.to_owned()))
                .collect();
            c.refs.push(Reference {
                from: i,
                fields,
                dest: dest.into(),
                targets,
            });
            return;
        }
    }
    c.warn(format!(
        "{}: проверьте ограничение {}",
        c.out.model.tables[i].name,
        tag(v)
    ));
}

pub(super) fn read(c: &mut Catalog, path: &Path, root: Item<'_>) {
    for node in root.children() {
        let class = node.field("definition").unwrap_or(node);
        if class.kind() != "class_definition" {
            continue;
        }
        let (Some(name), Some(body)) = (class.field("name"), class.field("body")) else {
            continue;
        };
        let class_name = name.text();
        let django = class
            .field("superclasses")
            .is_some_and(|s| s.children().into_iter().any(|b| tag(b) == "Model"));
        let entries = assignments(body);
        let mut opts = Values::new();
        if let Some(meta) = body
            .children()
            .into_iter()
            .find(|x| {
                x.kind() == "class_definition"
                    && x.field("name").is_some_and(|n| n.text() == "Meta")
            })
            .and_then(|x| x.field("body"))
        {
            for (a, v) in assignments(meta) {
                if let Some(x) = v.field("right") {
                    opts.insert(a, x);
                }
            }
        }
        if yes(&opts, "abstract") || yes(&opts, "proxy") {
            continue;
        }
        let mut schema = "public".to_string();
        let mut comment = string(&opts, "db_table_comment").unwrap_or_default();
        let mut name = if django {
            string(&opts, "db_table").unwrap_or_else(|| {
                let dir = path.parent().unwrap_or(Path::new(""));
                let dir = if dir.ends_with("models") {
                    dir.parent().unwrap_or(dir)
                } else {
                    dir
                };
                let app = string(&opts, "app_label").unwrap_or_else(|| {
                    dir.file_name().unwrap_or_default().to_string_lossy().into()
                });
                let n = format!("{app}_{}", class_name.to_lowercase());
                c.warn(format!("{class_name}: имя таблицы принято за {n}"));
                n
            })
        } else if let Some(n) = entries
            .iter()
            .find(|(a, _)| *a == "__tablename__")
            .and_then(|(_, v)| v.field("right"))
            .and_then(Item::string)
        {
            n
        } else {
            continue;
        };
        if let Some((a, b)) = name.trim_matches('"').split_once("\".\"") {
            schema = a.into();
            name = b.into();
        } else {
            name = name.trim_matches('"').into();
        }
        let mut constraints = vec![];
        if let Some(v) = entries
            .iter()
            .find(|(a, _)| *a == "__table_args__")
            .and_then(|(_, v)| v.field("right"))
        {
            for n in if v.kind() == "tuple" {
                v.children()
            } else {
                vec![v]
            } {
                if n.kind() == "dictionary" {
                    for pair in n.children() {
                        if let (Some(key), Some(value)) = (
                            pair.field("key").and_then(Item::string),
                            pair.field("value").and_then(Item::string),
                        ) {
                            match key.as_str() {
                                "schema" => schema = value,
                                "comment" => comment = value,
                                _ => {}
                            }
                        }
                    }
                } else if n.kind() == "call" {
                    constraints.push(n);
                }
            }
        }
        let i = c.table(
            class_name,
            Table {
                schema,
                name,
                comment,
                columns: vec![],
            },
        );
        let mut keys = vec![];
        for (attr, stmt) in entries {
            if attr.starts_with('_') {
                continue;
            }
            let ann = stmt.field("type").map(Item::text).unwrap_or_default();
            let call = stmt.field("right").unwrap_or(stmt);
            let kind = if call.kind() == "call" {
                tag(call)
            } else if ann.contains("Mapped[") {
                "mapped_column"
            } else {
                continue;
            };
            let (pos, k) = args(call);
            if kind == "CompositePrimaryKey" {
                keys.extend(pos.into_iter().filter_map(Item::string));
                continue;
            }
            let mut col = Column {
                pk: yes(&k, "primary_key"),
                uuid_default: generator(&k),
                comment: string(&k, "db_comment")
                    .or_else(|| string(&k, "comment"))
                    .unwrap_or_default(),
                ..Default::default()
            };
            if django {
                let rel = matches!(kind, "ForeignKey" | "OneToOneField");
                if kind == "ManyToManyField" {
                    c.warn(format!(
                        "{class_name}.{attr}: проверьте промежуточную таблицу"
                    ));
                    continue;
                }
                if !rel && !kind.ends_with("Field") {
                    continue;
                }
                col.name = string(&k, "db_column").unwrap_or_else(|| {
                    if rel {
                        format!("{attr}_id")
                    } else {
                        attr.into()
                    }
                });
                col.ty = data_type(call).unwrap_or_default();
                col.required = !yes(&k, "null");
                col.identity = kind.ends_with("AutoField");
                if rel && let Some(v) = pos.first().or_else(|| k.get("to")) {
                    let target = v.string().unwrap_or_else(|| tag(*v).into());
                    let dest = if target == "self" {
                        class_name
                    } else {
                        target.rsplit('.').next().unwrap_or_default()
                    };
                    c.refs.push(Reference {
                        from: i,
                        fields: vec![attr.into()],
                        dest: dest.into(),
                        targets: vec![string(&k, "to_field").unwrap_or_default()],
                    });
                }
            } else if matches!(kind, "Column" | "mapped_column") {
                col.name = string(&k, "name")
                    .or_else(|| pos.first().and_then(|x| x.string()))
                    .unwrap_or_else(|| attr.into());
                col.ty = pos
                    .iter()
                    .copied()
                    .find_map(data_type)
                    .or_else(|| k.get("type_").copied().and_then(data_type))
                    .or_else(|| {
                        ann.split(|ch: char| !ch.is_alphanumeric() && ch != '_')
                            .find_map(base)
                            .map(String::from)
                    })
                    .unwrap_or_default();
                col.required = k.get("nullable").map_or(
                    !ann.is_empty() && !ann.contains("Optional") && !ann.contains("None"),
                    |v| v.text() == "False",
                );
                col.identity =
                    yes(&k, "autoincrement") || pos.iter().any(|v| tag(*v) == "Identity");
                for v in pos {
                    if tag(v) == "ForeignKey"
                        && let Some(s) = args(v).0.first().and_then(|a| a.string())
                        && let Some((dest, key)) = s.rsplit_once('.')
                    {
                        c.refs.push(Reference {
                            from: i,
                            fields: vec![attr.into()],
                            dest: dest.into(),
                            targets: vec![key.into()],
                        });
                    }
                }
            } else {
                continue;
            }
            if yes(&k, "unique") || yes(&k, "index") {
                c.warn(format!(
                    "{class_name}.{attr}: проверьте UNIQUE и индексы отдельно"
                ));
            }
            col.required |= col.pk;
            c.field(i, attr, col);
        }
        for key in keys {
            if let Some(j) = c.find(i, &key) {
                let col = &mut c.out.model.tables[i].columns[j];
                col.required = true;
                col.pk = true;
            }
        }
        if django && !c.out.model.tables[i].columns.iter().any(|v| v.pk) {
            c.field(
                i,
                "id",
                Column {
                    name: "id".into(),
                    ty: "bigint".into(),
                    pk: true,
                    required: true,
                    identity: true,
                    ..Default::default()
                },
            );
            c.warn(format!("{class_name}: неявный id принят за BigAutoField"));
        }
        for item in constraints {
            constraint(c, i, item);
        }
    }
}
