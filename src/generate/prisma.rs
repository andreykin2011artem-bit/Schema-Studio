use super::*;

// A schema fragment for an existing PostgreSQL datasource.
pub fn render(m: &Model, override_pk: Option<UuidDefault>) -> String {
    let mut used: HashSet<String> = [
        "String", "Boolean", "Int", "BigInt", "Float", "Decimal", "DateTime", "Json", "Bytes",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let classes = m
        .tables
        .iter()
        .map(|t| unique(&t.name, &mut used))
        .collect::<Vec<_>>();
    let mut scopes = vec![HashSet::new(); m.tables.len()];
    let names = m
        .tables
        .iter()
        .enumerate()
        .map(|(i, t)| {
            t.columns
                .iter()
                .map(|c| unique(&c.name, &mut scopes[i]))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let mut relations = vec![String::new(); m.tables.len()];
    for (n, g) in groups(m).into_iter().enumerate() {
        let (i, j) = (g[0].from, g[0].to);
        let a = unique(&format!("{}_ref", classes[j]), &mut scopes[i]);
        let b = unique(&format!("{}_rows", classes[i]), &mut scopes[j]);
        let src = g
            .iter()
            .map(|l| names[i][l.col].as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let dst = g
            .iter()
            .map(|l| names[j][l.target].as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let optional = if g
            .iter()
            .all(|l| m.tables[i].columns[l.col].required || m.tables[i].columns[l.col].pk)
        {
            ""
        } else {
            "?"
        };
        let singular = g.iter().all(|l| m.tables[i].columns[l.col].pk)
            && m.tables[i].columns.iter().filter(|c| c.pk).count() == g.len();
        relations[i] += &format!(
            "  {a} {}{optional} @relation(\"rel_{n}\", fields: [{src}], references: [{dst}])\n",
            classes[j]
        );
        relations[j] += &format!(
            "  {b} {}{} @relation(\"rel_{n}\")\n",
            classes[i],
            if singular { "?" } else { "[]" }
        );
    }
    let schemas = m
        .tables
        .iter()
        .map(|t| py(&t.schema))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>()
        .join(", ");
    let mut out = format!(
        "// PostgreSQL datasource: schemas = [{schemas}]\n// Review unique constraints, indexes and referential actions before use.\n"
    );
    for (i, t) in m.tables.iter().enumerate() {
        let pk = t
            .columns
            .iter()
            .enumerate()
            .filter(|(_, c)| c.pk)
            .map(|(j, _)| names[i][j].as_str())
            .collect::<Vec<_>>();
        out += &format!("\nmodel {} {{\n", classes[i]);
        for (j, c) in t.columns.iter().enumerate() {
            let k = kind(&c.ty).unwrap_or_default();
            let (typ, native) = match k.as_str() {
                "bigint" => ("BigInt", "".into()),
                "integer" => ("Int", "".into()),
                "smallint" => ("Int", " @db.SmallInt".into()),
                "uuid" => ("String", " @db.Uuid".into()),
                "text" => ("String", "".into()),
                "varchar" => ("String", " @db.VarChar".into()),
                "boolean" => ("Boolean", "".into()),
                "real" => ("Float", " @db.Real".into()),
                "double precision" => ("Float", "".into()),
                "jsonb" => ("Json", "".into()),
                "json" => ("Json", " @db.Json".into()),
                "bytea" => ("Bytes", "".into()),
                "date" => ("DateTime", " @db.Date".into()),
                "timestamp" => ("DateTime", " @db.Timestamp(6)".into()),
                "timestamptz" => ("DateTime", " @db.Timestamptz(6)".into()),
                "time" => ("DateTime", " @db.Time(6)".into()),
                "inet" => ("String", " @db.Inet".into()),
                "numeric" => ("Decimal", " @db.Decimal".into()),
                x if x.starts_with("varchar(") => ("String", format!(" @db.VarChar{}", &x[7..])),
                x if x.starts_with("numeric(") => ("Decimal", format!(" @db.Decimal{}", &x[7..])),
                _ => {
                    out += &format!("  // REVIEW unsupported type {}\n", py(&c.ty));
                    ("String", "".into())
                }
            };
            let opt = if c.required || c.pk { "" } else { "?" };
            let id = if c.pk && pk.len() == 1 { " @id" } else { "" };
            let default = if c.identity {
                " @default(autoincrement())".to_owned()
            } else {
                match c.generator(override_pk) {
                    UuidDefault::V4 => " @default(uuid())".into(),
                    UuidDefault::NativeV7 | UuidDefault::V7 => " @default(uuid(7))".into(),
                    other => other
                        .server()
                        .map(|(f, _)| format!(" @default(dbgenerated(\"{f}()\"))"))
                        .unwrap_or_default(),
                }
            };
            let map = if names[i][j] != c.name {
                format!(" @map({})", py(&c.name))
            } else {
                String::new()
            };
            out += &format!("  {} {typ}{opt}{id}{default}{native}{map}\n", names[i][j]);
        }
        out += &relations[i];
        if pk.len() > 1 {
            out += &format!("  @@id([{}])\n", pk.join(", "));
        }
        if pk.is_empty() {
            out += "  // REVIEW no primary key\n  @@ignore\n";
        }
        if classes[i] != t.name {
            out += &format!("  @@map({})\n", py(&t.name));
        }
        out += &format!("  @@schema({})\n}}\n", py(&t.schema));
    }
    out
}
