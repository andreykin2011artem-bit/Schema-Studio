use crate::db::{Login, Model};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io::Write, path::PathBuf};
#[cfg(windows)]
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

#[cfg(windows)]
fn crypt(data: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: data
            .len()
            .try_into()
            .map_err(|_| "Слишком большой профиль")?,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let null = std::ptr::null_mut();
    // DPAPI allocates the output with LocalAlloc. Copy before releasing the buffer.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                std::ptr::null(),
                null,
                null.cast(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                null,
                null.cast(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(bytes)
    }
}
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Library {
    #[serde(default)]
    pub plugins: Vec<PathBuf>,
    pub profiles: BTreeMap<String, Vec<u8>>,
    pub projects: BTreeMap<String, Model>,
}
pub fn directory() -> Result<PathBuf, String> {
    #[cfg(test)]
    return Ok(std::path::PathBuf::from("target/test-data")
        .join(format!("library-{}", std::process::id())));
    #[cfg(all(not(test), windows))]
    {
        let root =
            PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA недоступна")?);
        let legacy = root.join("PG-Map");
        let path = if legacy.join("library.json").is_file() {
            legacy
        } else {
            root.join("Schema Studio")
        };
        fs::create_dir_all(&path).map_err(|e| e.to_string())?;
        Ok(path)
    }
    #[cfg(all(not(test), target_os = "linux"))]
    {
        use std::os::unix::fs::DirBuilderExt;
        let root = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|v| PathBuf::from(v).join(".local/share")))
            .ok_or("Не задан каталог данных XDG_DATA_HOME или HOME")?;
        let path = root.join("schema-studio");
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&path)
            .map_err(|e| e.to_string())?;
        Ok(path)
    }
}
#[cfg(target_os = "linux")]
const KEYRING: &[u8] = b"secret-service-v1";
#[cfg(target_os = "linux")]
fn secret(name: &str, op: &str, data: Option<&[u8]>) -> Result<Vec<u8>, String> {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new("secret-tool");
    cmd.arg(op);
    if op == "store" {
        cmd.arg("--label=Schema Studio");
    }
    cmd.args(["application", "schema-studio", "profile", name]);
    let mut child=cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|_|"Установите libsecret-tools и включите Secret Service либо сохраните профиль без пароля.")?;
    let written = if let Some(data) = data {
        child.stdin.take().unwrap().write_all(data)
    } else {
        Ok(())
    };
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() || written.is_err() {
        return Err(
            "Проверьте доступ к связке ключей Secret Service. Можно сохранить профиль без пароля."
                .into(),
        );
    }
    Ok(out.stdout)
}
impl Library {
    pub fn load() -> Result<Self, String> {
        let path = directory()?.join("library.json");
        match fs::read(path) {
            Ok(data) => serde_json::from_slice(&data).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }
    }
    pub fn change(&mut self, f: impl FnOnce(&mut Self)) -> Result<(), String> {
        let dir = directory()?;
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("library.json");
        let tmp = dir.join(format!("library-{}.tmp", std::process::id()));
        let mut next = Self::load()?;
        f(&mut next);
        let data = serde_json::to_vec(&next).map_err(|e| e.to_string())?;
        fs::write(&tmp, data)
            .and_then(|_| fs::rename(&tmp, path))
            .map_err(|e| e.to_string())?;
        *self = next;
        Ok(())
    }
    pub fn save_login(&mut self, name: String, login: &Login) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("Укажите название профиля".into());
        }
        let data = serde_json::to_vec(login).map_err(|e| e.to_string())?;
        #[cfg(windows)]
        let bytes = crypt(&data, true)?;
        #[cfg(target_os = "linux")]
        let bytes = if login.password.is_empty() {
            self.clear_secret(&name)?;
            data
        } else {
            secret(&name, "store", Some(&data))?;
            KEYRING.to_vec()
        };
        self.change(|lib| {
            lib.profiles.insert(name, bytes);
        })
    }
    pub fn login(&self, name: &str) -> Result<Login, String> {
        let bytes = self.profiles.get(name).ok_or("Нет профиля")?;
        #[cfg(windows)]
        let data = crypt(bytes, false)?;
        #[cfg(target_os = "linux")]
        let data = if bytes == KEYRING {
            secret(name, "lookup", None)?
        } else {
            bytes.clone()
        };
        serde_json::from_slice(&data).map_err(|e| e.to_string())
    }
    #[cfg(target_os = "linux")]
    fn clear_secret(&self, name: &str) -> Result<(), String> {
        if self.profiles.get(name).is_some_and(|v| v == KEYRING) {
            secret(name, "clear", None)?;
        }
        Ok(())
    }
    pub fn remove_login(&mut self, name: &str) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        self.clear_secret(name)?;
        self.change(|lib| {
            lib.profiles.remove(name);
        })
    }
}
pub fn export(file: &str, code: &str) -> Result<String, String> {
    let dir = directory()?.join("exports");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for i in 0..10000 {
        let path = dir.join(if i == 0 {
            file.into()
        } else {
            format!("{i}_{file}")
        });
        match fs::File::create_new(&path) {
            Ok(mut f) => {
                f.write_all(code.as_bytes()).map_err(|e| e.to_string())?;
                return Ok(path.display().to_string());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Нет свободного имени файла".into())
}
#[cfg(all(test, windows))]
#[test]
fn encrypted_profile() {
    let mut lib = Library::default();
    let login = Login {
        password: "тестовый пароль".into(),
        ..Default::default()
    };
    let bytes = serde_json::to_vec(&login).unwrap();
    let cipher = crypt(&bytes, true).unwrap();
    assert_ne!(cipher, bytes);
    lib.profiles.insert("local".into(), cipher);
    assert_eq!(lib.login("local").unwrap().password, login.password);
    lib.save_login("one".into(), &login).unwrap();
    lib.save_login("two".into(), &Login::default()).unwrap();
    lib.change(|lib| {
        lib.projects.insert("Проект".into(), crate::db::demo());
    })
    .unwrap();
    let restored = Library::load().unwrap();
    assert_eq!(restored.login("one").unwrap().password, login.password);
    assert!(restored.login("two").unwrap().password.is_empty());
    assert_eq!(restored.projects["Проект"].tables.len(), 6);
    let path = export("models.py", "test").unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), "test");
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn linux_profile_without_password() {
    let mut lib = Library::default();
    lib.save_login("demo".into(), &Login::default()).unwrap();
    assert!(
        Library::load()
            .unwrap()
            .login("demo")
            .unwrap()
            .password
            .is_empty()
    );
    lib.remove_login("demo").unwrap();
    assert!(!Library::load().unwrap().profiles.contains_key("demo"));
}
#[cfg(all(test, target_os = "linux"))]
#[test]
#[ignore = "requires a disposable unlocked Secret Service session"]
fn linux_keyring() {
    let name = format!("studio-test-{}", std::process::id());
    let mut lib = Library::default();
    let login = Login {
        password: "тестовый пароль".into(),
        ..Default::default()
    };
    lib.save_login(name.clone(), &login).unwrap();
    assert_eq!(lib.profiles[&name], KEYRING);
    assert_eq!(
        Library::load().unwrap().login(&name).unwrap().password,
        login.password
    );
    lib.remove_login(&name).unwrap();
    assert!(secret(&name, "lookup", None).is_err());
}
