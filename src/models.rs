//! Static model import. Neither the project nor a language runtime is executed.
mod prisma;
mod python;
use crate::{
    db::{Column, Link, Model, Table, UuidDefault},
    exchange,
};
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use tree_sitter::{Node, Parser};

#[derive(Default)]
pub struct Imported {
    pub model: Model,
    pub warnings: Vec<String>,
}

struct Reference {
    from: usize,
    fields: Vec<String>,
    dest: String,
    targets: Vec<String>,
}

#[derive(Default)]
struct Catalog {
    out: Imported,
    names: HashMap<String, Vec<usize>>,
    attrs: Vec<HashMap<String, usize>>,
    refs: Vec<Reference>,
}
impl Catalog {
    fn warn(&mut self, msg: String) {
        if self.out.warnings.len() < 100 {
            self.out.warnings.push(msg);
        }
    }
    fn table(&mut self, class: &str, table: Table) -> usize {
        let i = self.out.model.tables.len();
        for key in [class.to_string(), table.name.clone(), table.label()] {
            let list = self.names.entry(key).or_default();
            if list.last() != Some(&i) {
                list.push(i);
            }
        }
        self.attrs.push(HashMap::new());
        self.out.model.tables.push(table);
        i
    }
    fn field(&mut self, i: usize, attr: &str, col: Column) {
        let fields = &mut self.out.model.tables[i].columns;
        self.attrs[i].insert(attr.to_owned(), fields.len());
        fields.push(col);
    }
    fn find(&self, i: usize, name: &str) -> Option<usize> {
        let cols = &self.out.model.tables[i].columns;
        if name.is_empty() {
            let mut keys = cols.iter().enumerate().filter(|(_, c)| c.pk);
            let first = keys.next()?.0;
            return keys.next().is_none().then_some(first);
        }
        self.attrs[i]
            .get(name)
            .copied()
            .or_else(|| cols.iter().position(|c| c.name == name))
    }
    fn resolve(mut self) -> Result<Imported, String> {
        for (n, r) in std::mem::take(&mut self.refs).into_iter().enumerate() {
            let i = r.from;
            let t = &self.out.model.tables[i];
            let local = format!("{}.{}", t.schema, r.dest);
            let Some(&[j]) = self
                .names
                .get(&local)
                .or_else(|| self.names.get(&r.dest))
                .map(Vec::as_slice)
            else {
                self.warn(format!(
                    "{}: не удалось определить связь с {}",
                    t.name, r.dest
                ));
                continue;
            };
            let pairs: Option<Vec<_>> = r
                .fields
                .iter()
                .zip(&r.targets)
                .map(|(x, y)| Some((self.find(i, x)?, self.find(j, y)?)))
                .collect();
            let Some(pairs) = pairs.filter(|p| {
                !p.is_empty() && p.len() == r.fields.len() && p.len() == r.targets.len()
            }) else {
                self.warn(format!("{}: проверьте ключ для {}", t.name, r.dest));
                continue;
            };
            for (col, target) in pairs {
                let ty = self.out.model.tables[j].columns[target].ty.clone();
                let c = &mut self.out.model.tables[i].columns[col];
                c.fk = true;
                if c.ty.is_empty() {
                    c.ty = ty;
                }
                self.out.model.links.push(Link {
                    from: i,
                    col,
                    to: j,
                    target,
                    name: format!("model_fk_{n}"),
                });
            }
        }
        for t in &mut self.out.model.tables {
            for c in &mut t.columns {
                if c.ty.is_empty() {
                    c.ty = "UNKNOWN".into();
                    if self.out.warnings.len() < 100 {
                        self.out
                            .warnings
                            .push(format!("{}.{}: проверьте тип поля", t.name, c.name));
                    }
                }
            }
        }
        if self.out.model.tables.is_empty() {
            return Err(format!(
                "Модели Django, SQLAlchemy и Prisma не найдены. {}",
                self.out.warnings.first().map(String::as_str).unwrap_or("")
            ));
        }
        exchange::validate(&self.out.model)?;
        Ok(self.out)
    }
}

#[derive(Clone, Copy)]
struct Item<'a> {
    node: Node<'a>,
    source: &'a str,
}
impl<'a> Item<'a> {
    fn kind(self) -> &'static str {
        self.node.kind()
    }
    fn text(self) -> &'a str {
        &self.source[self.node.byte_range()]
    }
    fn field(self, name: &str) -> Option<Self> {
        self.node
            .child_by_field_name(name)
            .map(|node| Self { node, ..self })
    }
    fn children(self) -> Vec<Self> {
        let mut cursor = self.node.walk();
        self.node
            .named_children(&mut cursor)
            .filter(|n| !n.is_extra())
            .map(|node| Self { node, ..self })
            .collect()
    }
    fn first(self) -> Option<Self> {
        self.node.named_child(0).map(|node| Self { node, ..self })
    }
    fn string(self) -> Option<String> {
        if self.kind() != "string" {
            return None;
        }
        let raw = self.text();
        if let Ok(s) = serde_json::from_str::<String>(raw) {
            return Some(s);
        }
        let raw = raw.strip_prefix(['u', 'U']).unwrap_or(raw);
        let quote = ["'''", "\"\"\"", "'", "\""]
            .into_iter()
            .find(|q| raw.starts_with(q))?;
        let s = raw.strip_prefix(quote)?.strip_suffix(quote)?;
        let mut out = String::new();
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                ch @ ('\\' | '\'' | '"') => out.push(ch),
                ch @ ('x' | 'u' | 'U') => {
                    let count = match ch {
                        'x' => 2,
                        'u' => 4,
                        _ => 8,
                    };
                    let hex = chars.by_ref().take(count).collect::<String>();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                }
                ch => {
                    out.push('\\');
                    out.push(ch);
                }
            }
        }
        Some(out)
    }
}

fn files(path: &Path) -> Result<Vec<PathBuf>, String> {
    let mut todo = vec![path.to_owned()];
    let mut result = vec![];
    while let Some(path) = todo.pop() {
        let meta = fs::symlink_metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if meta.is_symlink() {
            continue;
        }
        #[cfg(windows)]
        if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
            continue;
        }
        if meta.is_dir() {
            for item in fs::read_dir(&path).map_err(|e| e.to_string())? {
                let entry = item.map_err(|e| e.to_string())?;
                let p = entry.path();
                if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
                    let file = entry.file_name();
                    let name = file.to_string_lossy();
                    if name.starts_with('.')
                        || matches!(
                            name.as_ref(),
                            "node_modules"
                                | "venv"
                                | "__pycache__"
                                | "target"
                                | "dist"
                                | "migrations"
                                | "site-packages"
                        )
                        || p.join("pyvenv.cfg").exists()
                    {
                        continue;
                    }
                    todo.push(p);
                } else if matches!(
                    p.extension().and_then(|s| s.to_str()),
                    Some("py" | "prisma")
                ) {
                    todo.push(p);
                }
            }
        } else if meta.is_file()
            && matches!(
                path.extension().and_then(|s| s.to_str()),
                Some("py" | "prisma")
            )
        {
            result.push(path);
            if result.len() > 2000 {
                return Err("Выберите каталог с моделями до 2000 файлов".into());
            }
        }
    }
    result.sort();
    Ok(result)
}
pub fn load(path: &Path) -> Result<Imported, String> {
    let mut catalog = Catalog::default();
    let mut python = Parser::new();
    let mut prisma = Parser::new();
    python
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .map_err(|e| e.to_string())?;
    prisma
        .set_language(&tree_sitter_prisma_io::LANGUAGE.into())
        .map_err(|e| e.to_string())?;
    let mut remaining = 32 * 1024 * 1024;
    for p in files(path)? {
        let mut buf = Vec::new();
        fs::File::open(&p)
            .and_then(|f| f.take(remaining + 1).read_to_end(&mut buf))
            .map_err(|e| e.to_string())?;
        if buf.len() as u64 > remaining {
            return Err("Слишком много кода. Выберите подкаталог до 32 МБ".into());
        }
        remaining -= buf.len() as u64;
        let Ok(text) = std::str::from_utf8(&buf) else {
            catalog.warn(format!("{}: требуется UTF-8", p.display()));
            continue;
        };
        let source = text.trim_start_matches('\u{feff}');
        let is_py = p.extension().is_some_and(|s| s == "py");
        let parser = if is_py { &mut python } else { &mut prisma };
        let tree = parser
            .parse(source, None)
            .ok_or("Не удалось разобрать файл")?;
        let root = Item {
            node: tree.root_node(),
            source,
        };
        if root.node.has_error() {
            catalog.warn(format!(
                "{}: синтаксическая ошибка, проверьте импорт",
                p.display()
            ));
        }
        if is_py {
            python::read(&mut catalog, &p, root)
        } else {
            prisma::read(&mut catalog, root)
        }
    }
    catalog.resolve()
}

pub fn shop_demo() -> Result<Imported, String> {
    let source = include_str!("../examples/shop_v2.py");
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .map_err(|e| e.to_string())?;
    let tree = parser
        .parse(source, None)
        .ok_or("Не удалось разобрать пример моделей")?;
    let mut catalog = Catalog::default();
    python::read(
        &mut catalog,
        Path::new("shop_v2.py"),
        Item {
            node: tree.root_node(),
            source,
        },
    );
    catalog.resolve()
}

#[test]
fn bundled_demo_loads_without_external_files() {
    let sample = shop_demo().expect("embedded model example");
    assert_eq!(sample.model.tables.len(), 7);
    assert!(!sample.model.links.is_empty());
}
