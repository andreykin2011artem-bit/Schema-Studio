use super::*;

fn attrs(node: Item<'_>) -> HashMap<&str, Vec<Item<'_>>> {
    let mut map = HashMap::new();
    for a in node.children() {
        if !matches!(a.kind(), "attribute" | "block_attribute_declaration") {
            continue;
        }
        let Some(expr) = a.first() else { continue };
        if expr.kind() == "call_expression" {
            let parts = expr.children();
            if let [name, args] = parts.as_slice() {
                map.insert(name.text(), args.children());
            }
        } else {
            map.insert(expr.text(), vec![]);
        }
    }
    map
}
fn text_arg(attrs: &HashMap<&str, Vec<Item<'_>>>, key: &str, default: &str) -> String {
    attrs
        .get(key)
        .and_then(|a| a.first())
        .and_then(|s| s.string())
        .unwrap_or_else(|| default.into())
}
fn names(item: Item<'_>) -> Vec<String> {
    item.children()
        .into_iter()
        .filter_map(|f| match f.kind() {
            "identifier" => Some(f.text().into()),
            "call_expression" => f.first().map(|x| x.text().into()),
            _ => None,
        })
        .collect()
}

pub(super) fn read(c: &mut Catalog, root: Item<'_>) {
    for model in root
        .children()
        .into_iter()
        .filter(|x| x.kind() == "model_declaration")
    {
        let nodes = model.children();
        let [class, block] = nodes.as_slice() else {
            continue;
        };
        let class = class.text();
        let opts = attrs(*block);
        let keys = opts
            .get("id")
            .and_then(|v| v.first().copied())
            .map(names)
            .unwrap_or_default();
        let i = c.table(
            class,
            Table {
                schema: text_arg(&opts, "schema", "public"),
                name: text_arg(&opts, "map", class),
                columns: vec![],
                comment: String::new(),
            },
        );
        for node in block
            .children()
            .into_iter()
            .filter(|x| x.kind() == "column_declaration")
        {
            let parts = node.children();
            let [field, column, ..] = parts.as_slice() else {
                continue;
            };
            let attr = field.text();
            let kind = column.text();
            let opts = attrs(node);
            if kind.ends_with("[]") {
                if matches!(
                    kind.trim_end_matches("[]"),
                    "String"
                        | "Int"
                        | "BigInt"
                        | "Boolean"
                        | "Float"
                        | "DateTime"
                        | "Decimal"
                        | "Json"
                        | "Bytes"
                ) {
                    c.warn(format!("{class}.{attr}: массив пропущен"));
                }
                continue;
            }
            let required = !kind.ends_with('?');
            let kind = kind.trim_end_matches('?');
            if let Some(args) = opts.get("relation") {
                let mut fields = vec![];
                let mut targets = vec![];
                for x in args {
                    if let [key, list] = x.children().as_slice() {
                        match key.text() {
                            "fields" => fields = names(*list),
                            "references" => targets = names(*list),
                            _ => {}
                        }
                    }
                }
                if !fields.is_empty() {
                    c.refs.push(Reference {
                        from: i,
                        fields,
                        targets,
                        dest: kind.into(),
                    });
                }
                continue;
            }
            let mut ty = match kind {
                "String" => "text",
                "Boolean" => "boolean",
                "Int" => "integer",
                "BigInt" => "bigint",
                "Float" => "double precision",
                "DateTime" => "timestamp",
                "Decimal" => "numeric",
                "Json" => "jsonb",
                "Bytes" => "bytea",
                _ => {
                    c.warn(format!(
                        "{class}.{attr}: пропущена обратная связь или неизвестный тип"
                    ));
                    continue;
                }
            }
            .to_owned();
            for (native, params) in &opts {
                ty = match *native {
                    "db.Uuid" => "uuid",
                    "db.Inet" => "inet",
                    "db.SmallInt" => "smallint",
                    "db.Timestamptz" => "timestamptz",
                    "db.Date" => "date",
                    "db.Json" => "json",
                    "db.Real" => "real",
                    "db.Time" => "time",
                    "db.VarChar" | "db.Decimal" => {
                        let mut sql = if *native == "db.VarChar" {
                            "varchar"
                        } else {
                            "numeric"
                        }
                        .to_string();
                        if !params.is_empty() {
                            sql += &format!(
                                "({})",
                                params
                                    .iter()
                                    .map(|x| x.text())
                                    .collect::<Vec<_>>()
                                    .join(",")
                            );
                        }
                        ty = sql;
                        continue;
                    }
                    _ => continue,
                }
                .into();
            }
            let default = opts
                .get("default")
                .and_then(|a| a.first())
                .map(|s| s.text().replace(' ', ""))
                .unwrap_or_default();
            let uuid_default = match default.as_str() {
                "uuid(7)" => UuidDefault::V7,
                "uuid()" | "uuid(4)" => UuidDefault::V4,
                x if x.contains("gen_random_uuid") => UuidDefault::DbV4,
                x if x.contains("uuidv7") => UuidDefault::DbV7,
                _ => UuidDefault::Manual,
            };
            let pk = opts.contains_key("id") || keys.iter().any(|k| k == attr);
            c.field(
                i,
                attr,
                Column {
                    name: text_arg(&opts, "map", attr),
                    ty,
                    pk,
                    required: required || pk,
                    identity: default == "autoincrement()",
                    uuid_default,
                    ..Default::default()
                },
            );
        }
    }
}
