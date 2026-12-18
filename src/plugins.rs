use crate::{db::Model, store};
#[cfg(test)]
mod tests;
use serde::Deserialize;
use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
const LIMIT: usize = 8 * 1024 * 1024;
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub dialect: String,
    #[serde(default)]
    pub dialects: Vec<String>,
    #[serde(default)]
    pub default_port: u16,
    api_version: u32,
    pub name: String,
    pub version: String,
    pub runtime: String,
    pub entry: String,
}
impl Manifest {
    pub fn database(&self) -> bool {
        self.kind.as_deref() == Some("database")
    }
    pub fn migration(&self) -> bool {
        self.kind.as_deref() == Some("migration")
    }
    pub fn accepts(&self, dialect: &str) -> bool {
        !self.database() && (self.dialects.is_empty() || self.dialects.iter().any(|s| s == dialect))
    }
}
pub fn installed(lib: &store::Library) -> Vec<PathBuf> {
    let mut paths = lib.plugins.clone();
    if let Ok(exe) = std::env::current_exe()
        && let Some(root) = exe.parent()
    {
        for adapter in ["mysql", "mongodb"] {
            let path = root.join("plugins").join(adapter).join("plugin.json");
            if path.is_file() && !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    paths
}
#[derive(Deserialize)]
pub struct Output {
    pub files: Vec<Generated>,
    #[serde(default)]
    pub warnings: Vec<String>,
}
#[derive(Deserialize)]
pub struct Generated {
    pub name: String,
    pub content: String,
}
pub fn builtin() -> Manifest {
    serde_json::from_str(include_str!("../plugins/sequelize/plugin.json"))
        .expect("bundled manifest")
}
pub fn inspect(path: &Path) -> Result<Manifest, String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(65537).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() > 65536 {
        return Err("plugin.json больше 64 КБ".into());
    }
    let m: Manifest = serde_json::from_slice(&bytes).map_err(|e| format!("plugin.json: {e}"))?;
    if !matches!(
        m.kind.as_deref(),
        None | Some("generator" | "database" | "migration")
    ) || m.database() && (m.dialect.is_empty() || m.default_port == 0)
    {
        return Err("Укажите kind и для адаптера БД — dialect и defaultPort".into());
    }
    if m.api_version != 1 || m.name.trim().is_empty() || m.name.len() > 100 || m.version.len() > 32
    {
        return Err("Проверьте название, версию и apiVersion (1)".into());
    }
    let entry = Path::new(&m.entry);
    if entry.file_name() != Some(entry.as_os_str()) || m.entry.contains(':') {
        return Err("entry должен быть именем файла рядом с plugin.json".into());
    }
    let ext = entry.extension().and_then(|x| x.to_str()).unwrap_or("");
    if !(matches!(
        (m.runtime.as_str(), ext),
        ("node", "js" | "cjs" | "mjs") | ("python", "py") | ("exe", "exe")
    ) || (cfg!(target_os = "linux") && m.runtime == "exe"))
    {
        return Err(
            "Поддерживаются node (.js, .cjs, .mjs), python (.py) и exe (исполняемый файл)".into(),
        );
    }
    if !path.with_file_name(entry).is_file() {
        return Err(format!("Не найден {}", m.entry));
    }
    Ok(m)
}
pub fn migrate(path: &Path, input: Vec<u8>) -> Result<Output, String> {
    if !inspect(path)?.migration() {
        return Err("Выберите генератор миграций".into());
    }
    parse(&execute(Some(path), input, false)?)
}
fn parse(data: &[u8]) -> Result<Output, String> {
    if data.len() > LIMIT {
        return Err("Ответ больше 8 МБ".into());
    }
    let out: Output =
        serde_json::from_slice(data).map_err(|e| format!("Ожидается JSON с файлами: {e}"))?;
    if out.files.is_empty() || out.files.len() > 256 {
        return Err("Допустимо от 1 до 256 файлов".into());
    }
    let mut names = HashSet::new();
    for f in &out.files {
        let s = &f.name;
        let base = s.split('.').next().unwrap_or("").to_ascii_uppercase();
        if s.len() > 128
            || s.starts_with('.')
            || s.ends_with('.')
            || base.is_empty()
            || !s
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            || matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || ((base.starts_with("COM") || base.starts_with("LPT"))
                && base.len() == 4
                && base.as_bytes()[3].is_ascii_digit())
            || !names.insert(s.to_ascii_lowercase())
        {
            return Err("Недопустимое или повторяющееся имя файла в ответе".into());
        }
    }
    Ok(out)
}
pub fn request(model: &Model) -> Result<Vec<u8>, String> {
    serde_json::to_vec(&serde_json::json!({"apiVersion":1,"operation":"generate","dialect":model.dialect,"schema":{"tables":model.tables,"links":model.links}})).map_err(|e|e.to_string())
}
fn reader<R: Read + Send + 'static>(stream: R, limit: usize) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut data = Vec::new();
        if stream.take(limit as u64 + 1).read_to_end(&mut data).is_ok() {
            let _ = tx.send(data);
        }
    });
    rx
}
pub fn run(path: Option<&Path>, model: &Model) -> Result<Output, String> {
    let m = path.map(inspect).transpose()?.unwrap_or_else(builtin);
    if m.migration() || !m.accepts(&model.dialect) {
        return Err("Генератор не поддерживает эту СУБД".into());
    }
    parse(&execute(path, request(model)?, false)?)
}
#[derive(Deserialize)]
struct Response {
    #[serde(default)]
    tables: Vec<crate::db::Table>,
    #[serde(default)]
    links: Vec<crate::db::Link>,
    error: Option<String>,
}
pub fn connect(login: &crate::db::Login) -> Result<Model, String> {
    let path = login.adapter.as_deref().ok_or("Выберите адаптер")?;
    let m = inspect(path)?;
    if !m.database() {
        return Err("Нужен адаптер базы данных".into());
    }
    let port = login
        .port
        .parse::<u16>()
        .ok()
        .filter(|p| *p != 0)
        .ok_or("Некорректный порт")?;
    if login.database.trim().is_empty() || login.host.trim().is_empty() {
        return Err("Укажите сервер и базу".into());
    }
    let req = serde_json::json!({"apiVersion":1,"operation":"introspect","dialect":m.dialect,"connection":{
        "host":login.host.trim(),"port":port,"database":login.database,"user":login.user,"password":login.password,"tls":login.tls,
        "authSource":login.auth_source,"sampleLimit":if login.sample{50}else{0}
    }});
    let data = execute(
        Some(path),
        serde_json::to_vec(&req).map_err(|e| e.to_string())?,
        true,
    )?;
    if data.len() > LIMIT {
        return Err("Структура больше 8 МБ".into());
    }
    let response: Response =
        serde_json::from_slice(&data).map_err(|_| "Неверный ответ адаптера")?;
    if let Some(code) = response.error {
        return Err(match code.as_str() {
            "auth" => "Проверьте учётные данные, базу авторизации и права.",
            "driver" => "Не найден драйвер Node.js. Установите зависимости плагина.",
            "tls" => "Проверьте TLS и сертификат сервера.",
            "network" => "Проверьте сервер, порт и TLS.",
            _ => "Адаптер не смог прочитать структуру. Проверьте базу и настройки подключения.",
        }
        .into());
    }
    let mut model = Model {
        dialect: m.dialect,
        tables: response.tables,
        links: response.links,
        positions: vec![],
    };
    crate::exchange::validate(&model)?;
    for l in &model.links {
        model.tables[l.from].columns[l.col].fk = true;
    }
    Ok(model)
}
fn execute(path: Option<&Path>, input: Vec<u8>, database: bool) -> Result<Vec<u8>, String> {
    let cmd = if let Some(path) = path {
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        let manifest = inspect(&path)?;
        if manifest.database() != database {
            return Err("Тип плагина изменился".into());
        }
        let entry = path.with_file_name(manifest.entry);
        let mut cmd = match manifest.runtime.as_str() {
            "node" => {
                let mut c = Command::new("node");
                c.arg(&entry);
                c
            }
            "python" => {
                let mut c = Command::new(if cfg!(windows) {
                    "python.exe"
                } else {
                    "python3"
                });
                c.args(["-X", "utf8"]).arg(&entry);
                c
            }
            _ => Command::new(entry),
        };
        cmd.current_dir(path.parent().ok_or("Нет каталога")?);
        cmd
    } else {
        let mut c = Command::new("node");
        c.args([
            "--input-type=commonjs",
            "-e",
            include_str!("../plugins/sequelize/generate.cjs"),
        ]);
        c
    };
    process(cmd, input, database)
}
fn process(mut cmd: Command, input: Vec<u8>, database: bool) -> Result<Vec<u8>, String> {
    cmd.env_clear();
    for key in [
        "SystemRoot",
        "WINDIR",
        "PATH",
        "HOME",
        "LANG",
        "LC_ALL",
        "TMPDIR",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "PATHEXT",
    ] {
        if let Some(val) = std::env::var_os(key) {
            cmd.env(key, val);
        }
    }
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x08000000);
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            format!(
                "Не удалось запустить {}. Проверьте установку и PATH. {e}",
                cmd.get_program().to_string_lossy()
            )
        })?;
    let mut stdin = child.stdin.take().unwrap();
    thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let stdout = reader(child.stdout.take().unwrap(), LIMIT);
    let stderr = reader(child.stderr.take().unwrap(), 8192);
    let now = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    if database {
                        return Err(format!(
                            "Адаптер завершился с ошибкой ({status}). Проверьте драйвер и Node.js."
                        ));
                    }
                    let err = stderr
                        .recv_timeout(Duration::from_millis(500))
                        .unwrap_or_default();
                    return Err(format!(
                        "Ошибка плагина ({status}): {}",
                        String::from_utf8_lossy(&err)
                    ));
                }
                return stdout
                    .recv_timeout(Duration::from_secs(1))
                    .map_err(|_| "Плагин не закрыл поток вывода".to_string());
            }
            Ok(None) if now.elapsed() < Duration::from_secs(20) => {
                thread::sleep(Duration::from_millis(30))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Генератор не завершился за 20 секунд".into());
            }
        }
    }
}
pub fn save(out: &Output) -> Result<PathBuf, String> {
    let parent = store::directory()?.join("exports");
    fs::create_dir_all(&parent).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let dir = parent.join(format!("generated-{stamp}"));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    for f in &out.files {
        fs::File::create_new(dir.join(&f.name))
            .and_then(|mut file| file.write_all(f.content.as_bytes()))
            .map_err(|e| e.to_string())?;
    }
    Ok(dir)
}
