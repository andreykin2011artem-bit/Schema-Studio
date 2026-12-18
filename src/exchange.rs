use crate::db::Model;
#[cfg(test)]
mod tests;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
#[cfg(windows)]
use std::{ffi::OsString, os::windows::ffi::OsStringExt};
#[cfg(windows)]
use windows_sys::Win32::UI::{Controls::Dialogs::*, Input::KeyboardAndMouse::GetActiveWindow};

const LIMIT: u64 = 32 * 1024 * 1024;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    format: String,
    version: u32,
    name: String,
    schema: Model,
}
pub(crate) fn validate(m: &Model) -> Result<(), String> {
    if m.dialect.is_empty()
        || m.dialect.len() > 48
        || !m
            .dialect
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    {
        return Err("Некорректный идентификатор СУБД".into());
    }
    let valid = |s: &str| {
        if m.dialect == "postgresql" {
            crate::generate::valid(s)
        } else {
            !s.is_empty() && s.len() <= 4096 && !s.contains('\0')
        }
    };
    if !m.positions.is_empty()
        && (m.positions.len() != m.tables.len()
            || m.positions
                .iter()
                .flatten()
                .any(|x| !x.is_finite() || x.abs() > 10_000_000.))
    {
        return Err("Некорректные координаты таблиц".into());
    }
    let mut tables = HashSet::new();
    for t in &m.tables {
        if !valid(&t.schema) || !valid(&t.name) || !tables.insert((&t.schema, &t.name)) {
            return Err("Пустое, слишком длинное или повторяющееся имя таблицы".into());
        }
        let mut columns = HashSet::new();
        for c in &t.columns {
            if !valid(&c.name)
                || !columns.insert(&c.name)
                || c.ty.trim().is_empty()
                || c.ty.contains('\0')
            {
                return Err(format!("Проверьте поля таблицы {}", t.label()));
            }
        }
    }
    for l in &m.links {
        if m.tables
            .get(l.from)
            .and_then(|t| t.columns.get(l.col))
            .is_none()
            || m.tables
                .get(l.to)
                .and_then(|t| t.columns.get(l.target))
                .is_none()
        {
            return Err("Связь ссылается на отсутствующее поле".into());
        }
    }
    Ok(())
}
pub fn save(path: &Path, name: &str, m: &Model) -> Result<(), String> {
    validate(m)?;
    let doc = Document {
        format: "pg-map".into(),
        version: 1,
        name: name.into(),
        schema: m.clone(),
    };
    save_json(path, &doc)
}
pub fn save_json(path: &Path, doc: &impl Serialize) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(doc).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("Размер схемы превышает 32 МБ".into());
    }
    let tmp = path.with_extension(format!("pgmap.{}.tmp", std::process::id()));
    let mut f = File::create_new(&tmp).map_err(|e| e.to_string())?;
    let result = f.write_all(&bytes).and_then(|_| f.sync_all());
    drop(f);
    result.and_then(|_| fs::rename(&tmp, path)).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}
pub fn load(path: &Path) -> Result<(String, Model, usize), String> {
    let bytes = read_bytes(path)?;
    parse_schema(path, &bytes)
}
pub fn read_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("Размер файла превышает 32 МБ".into());
    }
    Ok(bytes)
}
fn parse_schema(path: &Path, bytes: &[u8]) -> Result<(String, Model, usize), String> {
    if path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("sql"))
    {
        let text = std::str::from_utf8(bytes).map_err(|_| "Сохраните SQL в кодировке UTF-8")?;
        let (model, skipped) = crate::ddl::parse(text)?;
        validate(&model)?;
        return Ok((String::new(), model, skipped));
    }
    let mut doc: Document = serde_json::from_slice(bytes).map_err(|e| {
        format!(
            "Не удалось прочитать схему. Строка {}, столбец {}.",
            e.line(),
            e.column()
        )
    })?;
    if doc.format != "pg-map" || doc.version != 1 {
        return Err("Неподдерживаемый формат или версия схемы".into());
    }
    validate(&doc.schema)?;
    for l in &doc.schema.links {
        doc.schema.tables[l.from].columns[l.col].fk = true;
    }
    Ok((doc.name, doc.schema, 0))
}
pub fn choose_map(save: bool) -> Result<Option<PathBuf>, String> {
    choose_file(save, false, false, false, true)
}
pub fn choose(save: bool) -> Result<Option<PathBuf>, String> {
    choose_file(save, false, false, false, false)
}
pub fn choose_plugin() -> Result<Option<PathBuf>, String> {
    choose_file(false, true, false, false, false)
}
pub fn choose_sqlite() -> Result<Option<PathBuf>, String> {
    choose_file(false, false, true, false, false)
}
pub fn choose_models() -> Result<Option<PathBuf>, String> {
    choose_file(false, false, false, true, false)
}
#[cfg(target_os = "linux")]
fn choose_file(
    save: bool,
    plugin: bool,
    sqlite: bool,
    code: bool,
    map: bool,
) -> Result<Option<PathBuf>, String> {
    let dialog = rfd::FileDialog::new();
    if map {
        let dialog = dialog
            .set_title("Карта микросервисов")
            .add_filter("Schema Studio", &["ssmap"]);
        let path = if save {
            dialog.set_file_name("services.ssmap").save_file()
        } else {
            dialog.pick_file()
        };
        if path.as_ref().is_some_and(|p| {
            !p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ssmap"))
        }) {
            return Err("Используйте расширение .ssmap".into());
        }
        return Ok(path);
    }
    if save {
        let Some(path) = dialog
            .set_title("Поделиться схемой")
            .add_filter("Schema Studio", &["pgmap"])
            .set_file_name("schema.pgmap")
            .save_file()
        else {
            return Ok(None);
        };
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pgmap"))
        {
            return Err("Используйте расширение .pgmap".into());
        }
        return Ok(Some(path));
    }
    let dialog = if code {
        dialog
            .set_title("Модели проекта")
            .add_filter("Django, SQLAlchemy, Prisma", &["py", "prisma"])
    } else if plugin {
        dialog
            .set_title("Подключить plugin.json")
            .add_filter("JSON", &["json"])
    } else if sqlite {
        dialog
            .set_title("Открыть SQLite только для чтения")
            .add_filter("SQLite", &["db", "sqlite", "sqlite3", "db3"])
            .add_filter("Все файлы", &["*"])
    } else {
        dialog
            .set_title("Импортировать схему")
            .add_filter("Schema Studio и SQL", &["pgmap", "sql"])
    };
    Ok(dialog.pick_file())
}
#[cfg(windows)]
fn choose_file(
    save: bool,
    plugin: bool,
    sqlite: bool,
    code: bool,
    map: bool,
) -> Result<Option<PathBuf>, String> {
    let mut buf = vec![0u16; 32768];
    if save {
        for (slot, c) in buf.iter_mut().zip(
            (if map {
                "services.ssmap"
            } else {
                "schema.pgmap"
            })
            .encode_utf16(),
        ) {
            *slot = c
        }
    }
    let filter: Vec<u16> = if map {"Карта микросервисов\0*.ssmap\0\0"}else if code {"Модели проекта\0*.py;*.prisma\0\0"}else if sqlite{"SQLite\0*.db;*.sqlite;*.sqlite3;*.db3\0Все файлы\0*.*\0\0"}else if plugin{"Манифест плагина (plugin.json)\0plugin.json\0\0"}else if save {
        "Schema Studio (*.pgmap)\0*.pgmap\0\0"
    } else {
        "Schema Studio и SQL\0*.pgmap;*.sql\0PostgreSQL (*.sql)\0*.sql\0Schema Studio (*.pgmap)\0*.pgmap\0\0"
    }
    .encode_utf16()
    .collect();
    let title: Vec<u16> = if map {
        "Карта микросервисов\0"
    } else if code {
        "Модели проекта\0"
    } else if sqlite {
        "Открыть SQLite только для чтения\0"
    } else if plugin {
        "Подключить плагин Schema Studio\0"
    } else if save {
        "Поделиться схемой\0"
    } else {
        "Импортировать схему\0"
    }
    .encode_utf16()
    .collect();
    let ext: Vec<u16> = if map {
        "ssmap\0"
    } else if code || sqlite {
        "\0"
    } else if plugin {
        "json\0"
    } else {
        "pgmap\0"
    }
    .encode_utf16()
    .collect();
    // All UTF-16 buffers stay alive for the duration of the synchronous Windows dialog.
    let mut data = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: unsafe { GetActiveWindow() },
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        lpstrTitle: title.as_ptr(),
        lpstrFilter: filter.as_ptr(),
        lpstrDefExt: ext.as_ptr(),
        nFilterIndex: 1,
        Flags: OFN_NOCHANGEDIR
            | OFN_EXPLORER
            | OFN_PATHMUSTEXIST
            | OFN_DONTADDTORECENT
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    let ok = unsafe {
        if save {
            GetSaveFileNameW(&mut data)
        } else {
            GetOpenFileNameW(&mut data)
        }
    };
    if ok == 0 {
        return match unsafe { CommDlgExtendedError() } {
            0 => Ok(None),
            err => Err(format!("Ошибка окна выбора файла Windows ({err})")),
        };
    }
    let end = buf.iter().position(|&x| x == 0).unwrap_or(buf.len());
    let path = PathBuf::from(OsString::from_wide(&buf[..end]));
    if map {
        return if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("ssmap"))
        {
            Ok(Some(path))
        } else {
            Err("Используйте расширение .ssmap".into())
        };
    }
    if plugin || sqlite || code {
        return Ok(Some(path));
    }
    if !path.extension().is_some_and(|s| {
        s.eq_ignore_ascii_case("pgmap") || (!save && s.eq_ignore_ascii_case("sql"))
    }) {
        return Err("Используйте расширение .pgmap".into());
    }
    Ok(Some(path))
}
