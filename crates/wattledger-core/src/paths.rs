use std::path::{Path, PathBuf};

/// Корень данных WattLedger: `%ProgramData%\WattLedger`.
///
/// Для тестов и отладки можно задать переменную окружения
/// `WATTLEDGER_DATA_DIR` — тогда все пути строятся от неё.
pub fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("WATTLEDGER_DATA_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    let program_data = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".to_string());
    PathBuf::from(program_data).join("WattLedger")
}

/// База данных: `%ProgramData%\WattLedger\wattledger.db`
pub fn db_path() -> PathBuf {
    data_dir().join("wattledger.db")
}

/// Логи: `%ProgramData%\WattLedger\logs`
pub fn logs_dir() -> PathBuf {
    data_dir().join("logs")
}

/// Корень установки: `%ProgramFiles%\WattLedger`
pub fn install_dir() -> PathBuf {
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".to_string());
    PathBuf::from(pf).join("WattLedger")
}

/// Каталог с временными файлами инсталлятора.
pub fn tmp_dir() -> PathBuf {
    data_dir().join("tmp")
}

/// Создаёт каталоги данных и логов (для сервиса).
pub fn ensure_dirs() -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir())?;
    std::fs::create_dir_all(logs_dir())?;
    Ok(())
}

/// Путь к файлу лога по дате: `logs\wattledger-YYYYMMDD.log`
pub fn log_file_for_day(date_tag: &str) -> PathBuf {
    logs_dir().join(format!("wattledger-{}.log", date_tag))
}

/// Проверка, что путь внутри expected (защита от выхода за пределы каталога).
pub fn is_under(path: &Path, parent: &Path) -> bool {
    let p = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let q = parent.canonicalize().unwrap_or_else(|_| parent.to_path_buf());
    p.starts_with(q)
}
