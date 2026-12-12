//! Keep CLI configuration tests independent of the developer's environment and mail server.

use std::{fs, io, process::Command};

fn sanity(dir: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_missive"));
    command
        .env_clear()
        .current_dir(dir)
        .args(["sanity", "--config", "custom.toml"]);
    command
}

#[test]
fn explicit_config_applies_environment_overrides() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("custom.toml"),
        "jmap_url = 'https://mail.example.com'\npage_size = 20\n[service]\nport = 8181\n",
    )?;
    let result = sanity(dir.path()).env("ACTON_PAGE_SIZE", "42").output()?;
    assert!(result.status.success());
    let report = String::from_utf8_lossy(&result.stdout);
    assert!(report.contains("https://mail.example.com"));
    assert!(report.contains("page_size is 42"));
    assert!(report.contains("service port is 8181"));
    Ok(())
}

#[test]
fn explicit_config_checks_redis_settings() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("custom.toml"),
        "jmap_url = 'https://mail.example.com'\n[session]\nstorage = 'redis'\n",
    )?;
    let result = sanity(dir.path()).output()?;
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stdout).contains("redis_url"));
    Ok(())
}

#[test]
fn missing_explicit_config_never_falls_back_to_the_current_directory() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("config.toml"),
        "jmap_url = 'https://mail.example.com'\n",
    )?;
    let result = sanity(dir.path()).output()?;
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("custom.toml"));
    Ok(())
}
