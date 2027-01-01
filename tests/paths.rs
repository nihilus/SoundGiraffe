mod common;

use common::Sandbox;
use soundgiraffe::paths;

#[test]
fn config_dir_override_and_file_helpers() {
    let sb = Sandbox::new("paths");
    assert_eq!(paths::config_dir(), sb.dir);
    assert_eq!(paths::file("settings.txt"), sb.dir.join("settings.txt"));
    assert_eq!(paths::file("library.json"), sb.dir.join("library.json"));
    assert_eq!(paths::ensure_config_dir().unwrap(), sb.dir);
    assert!(sb.dir.is_dir());
}

#[test]
fn cache_dir_uses_xdg_cache_home() {
    let sb = Sandbox::new("paths-cache");
    if cfg!(windows) {
        return;
    }
    assert_eq!(
        paths::cache_dir(),
        sb.dir.join("cache").join("soundgiraffe")
    );
}

#[test]
fn empty_override_falls_back_to_xdg() {
    let mut sb = Sandbox::new("paths-fallback");
    sb.set_var("SG_CONFIG_DIR", "");
    if cfg!(all(unix, not(target_os = "macos"))) {
        let xdg = sb.dir.clone();
        sb.set_var("XDG_CONFIG_HOME", &xdg);
    }
    let result = paths::config_dir();
    if cfg!(all(unix, not(target_os = "macos"))) {
        assert_eq!(result, sb.dir.join("soundgiraffe"));
    } else {
        assert!(result.ends_with("soundgiraffe"));
    }
}
