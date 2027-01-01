use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

static ENV_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub fn env_lock() -> MutexGuard<'static, ()> {
    ENV_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

pub struct Sandbox {
    pub dir: PathBuf,
    _guard: MutexGuard<'static, ()>,
    saved: Vec<(String, Option<OsString>)>,
}

#[allow(dead_code)]
impl Sandbox {
    pub fn new(name: &str) -> Self {
        let guard = env_lock();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "soundgiraffe-it-{}-{name}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create sandbox");

        let mut sb = Self {
            dir,
            _guard: guard,
            saved: Vec::new(),
        };
        sb.set_var("SG_CONFIG_DIR", &sb.dir.clone());
        sb.set_var("XDG_CACHE_HOME", &sb.dir.clone());
        sb
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    pub fn set_var(&mut self, key: &str, value: impl AsRef<OsStr>) {
        if !self.saved.iter().any(|(k, _)| k == key) {
            self.saved.push((key.to_string(), std::env::var_os(key)));
        }
        // SAFETY: env access in this test process is serialised by ENV_LOCK and
        // restored on Drop; no other process observes these mutations.
        unsafe {
            std::env::set_var(key, value);
        }
    }

    pub fn remove_var(&mut self, key: &str) {
        if !self.saved.iter().any(|(k, _)| k == key) {
            self.saved.push((key.to_string(), std::env::var_os(key)));
        }
        // SAFETY: same as set_var.
        unsafe {
            std::env::remove_var(key);
        }
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        // SAFETY: still holding ENV_LOCK for this process.
        unsafe {
            for (key, prev) in self.saved.drain(..).rev() {
                match prev {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
