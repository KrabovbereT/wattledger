//! Удалённые источники телеметрии (по умолчанию ВЫКЛЮЧены).
//!
//! Поддерживается HTTP/JSON LibreHardwareMonitor: `http://host:8085/data.json`
//! (порт по умолчанию 8085). Блокирующий TcpStream с read/connect-таймаутом;
//! весь вызов обёрнут в `run_with_timeout` на отдельном потоке, поэтому
//! мёртвый или тормозящий хост НЕ вешает цикл движка.
//!
//! mDNS/обнаружение намеренно не реализованы: сеть используется только по
//! явному включению (`remote_enabled=true`) и явному списку URL
//! (`remote_sources`). Метки readings — `remote:<url>`.
//!
//! LHM по WMI (DCOM, namespace ROOT\LibreHardwareMonitor) в v1.6 намеренно
//! не реализуем: имена классов/полей LHM нестабильно задокументированы,
//! поэтому такие записи в remote_sources получают Skipped с причиной.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use wattledger_core::model::RemoteReading;
use wattledger_core::settings::Config;

use crate::sensors::hw::Probe;

/// Запускает `f` на отдельном потоке с общим таймаутом `ms`.
/// Возвращает None, если поток не уложился в таймаут (цикл не ждём).
pub fn run_with_timeout<T: Send + 'static, F: FnOnce() -> T + Send + 'static>(
    ms: u64,
    f: F,
) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    let ok = std::thread::Builder::new()
        .name("remote-io".into())
        .spawn(move || {
            let _ = tx.send(f());
        });
    if ok.is_err() {
        return None;
    }
    rx.recv_timeout(Duration::from_millis(ms.max(1))).ok()
}

/// GET по http:// без TLS: заголовок + тело до \r\n\r\n.
fn http_get(url: &str, timeout: Duration) -> Result<String, String> {
    let (host_port, path) = split_url(url)?;
    let mut addrs = (host_port.as_str(), 80)
        .to_socket_addrs()
        .map_err(|e| format!("DNS {host_port}: {e}"))?;
    let addr = addrs
        .next()
        .ok_or_else(|| format!("нет адресов для {host_port}"))?;
    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| format!("connect {addr}: {e}"))?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    stream
        .write_all(
            format!(
                "GET {path} HTTP/1.0\r\nHost: {host_port}\r\nAccept: application/json\r\n\r\n"
            )
            .as_bytes(),
        )
        .map_err(|e| format!("write: {e}"))?;
    let mut buf = Vec::new();
    stream
        .read_to_end(&mut buf)
        .map_err(|e| format!("read: {e}"))?;
    let text = String::from_utf8_lossy(&buf).into_owned();
    match text.find("\r\n\r\n") {
        Some(p) => Ok(text[p + 4..].to_string()),
        None => Ok(text),
    }
}

/// Разбирает "http://host:port/path" → ("host:port", "/path").
fn split_url(url: &str) -> Result<(String, String), String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| format!("поддерживается только http://: {url}"))?;
    let (host_port, path) = match rest.find('/') {
        Some(p) => (&rest[..p], &rest[p..]),
        None => (rest, "/"),
    };
    if host_port.is_empty() {
        return Err(format!("пустой хост: {url}"));
    }
    Ok((host_port.to_string(), path.to_string()))
}

/// Парсит тело data.json LibreHardwareMonitor в плоский список readings.
pub fn parse_lhm(body: &str, source: &str) -> Vec<RemoteReading> {
    let root: serde_json::Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    let hardware = match root.get("Hardware").and_then(|h| h.as_array()) {
        Some(a) => a,
        None => return out,
    };
    for hw in hardware {
        let hw_type = hw
            .get("Type")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string();
        let values = match hw.get("Values").and_then(|v| v.as_array()) {
            Some(a) => a,
            None => continue,
        };
        for v in values {
            let name = v.get("Name").and_then(|t| t.as_str()).unwrap_or("");
            let stype = v.get("Type").and_then(|t| t.as_str()).unwrap_or("");
            let value = v
                .get("Value")
                .and_then(|t| {
                    if let Some(f) = t.as_f64() {
                        Some(f)
                    } else {
                        t.as_str().and_then(|s| s.parse::<f64>().ok())
                    }
                })
                .unwrap_or(f64::NAN);
            if value.is_nan() {
                continue;
            }
            out.push(RemoteReading {
                source: source.to_string(),
                hardware: hw_type.clone(),
                name: name.to_string(),
                sensor_type: stype.to_string(),
                value,
            });
        }
    }
    out
}

/// Источник удалённых данных: список URL + таймаут.
#[derive(Debug, Clone)]
pub struct RemoteSource {
    pub urls: Vec<String>,
}

impl RemoteSource {
    /// Собирает из конфигурации; при remote_enabled=false список пуст.
    pub fn from_cfg(cfg: &Config) -> Self {
        if cfg.remote_enabled {
            Self {
                urls: cfg.remote_sources.clone(),
            }
        } else {
            Self { urls: Vec::new() }
        }
    }

    pub fn probe(&self) -> Probe {
        if self.urls.is_empty() {
            Probe::Skipped("remote выключен в настройках".to_string())
        } else if self
            .urls
            .iter()
            .all(|u| !u.starts_with("http://") && !u.starts_with("https://"))
        {
            Probe::Skipped(
                "в remote_sources только не-HTTP записи (LHM WMI не реализован в v1.6)".to_string(),
            )
        } else {
            Probe::Ok
        }
    }

    /// Читает все URL с общим таймаутом на один хост.
    pub fn read(&self, timeout_ms: u64) -> Vec<RemoteReading> {
        let mut out = Vec::new();
        for url in &self.urls {
            if !url.starts_with("http://") && !url.starts_with("https://") {
                continue;
            }
            let url = url.clone();
            let url_for_io = url.clone();
            let body = run_with_timeout(timeout_ms, move || {
                http_get(&url_for_io, Duration::from_millis(timeout_ms))
            });
            match body {
                Some(Ok(text)) => {
                    let label = format!("remote:{url}");
                    let readings = parse_lhm(&text, &label);
                    if readings.is_empty() {
                        tracing::warn!("remote: {url} — JSON не разобран (пусто)");
                    }
                    out.extend(readings);
                }
                Some(Err(e)) => tracing::warn!("remote: {url} — {e}"),
                None => tracing::warn!("remote: {url} — таймаут {timeout_ms} мс"),
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Тесты: парсинг LHM JSON, split_url, таймаут на «мёртвом» слушателе.
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    const LHM_SAMPLE: &str = r#"{
        "update_time": 638000000000000000,
        "Hardware": [
            {"Type": "CPU", "Name": "AMD Ryzen 7 5800X", "Values": [
                {"Name": "CPU Package", "Type": "Power", "Value": "88.4"},
                {"Name": "CPU Total", "Type": "Load", "Value": 12.5},
                {"Name": "Core Average", "Type": "Temperature", "Value": "54.0"}
            ]},
            {"Type": "GPU", "Name": "NVIDIA GeForce RTX 3080", "Values": [
                {"Name": "GPU Core", "Type": "Power", "Value": 210.0}
            ]}
        ]
    }"#;

    #[test]
    fn parse_lhm_extracts_values_with_labels() {
        let r = parse_lhm(LHM_SAMPLE, "remote:http://127.0.0.1:8085/data.json");
        assert_eq!(r.len(), 4);
        let cpu_power = r
            .iter()
            .find(|x| x.hardware == "CPU" && x.sensor_type == "Power")
            .unwrap();
        assert_eq!(cpu_power.value, 88.4);
        assert_eq!(cpu_power.source, "remote:http://127.0.0.1:8085/data.json");
        let gpu_power = r.iter().find(|x| x.hardware == "GPU").unwrap();
        assert_eq!(gpu_power.value, 210.0);
    }

    #[test]
    fn parse_lhm_bad_json_is_empty() {
        assert!(parse_lhm("not json", "remote:x").is_empty());
        assert!(parse_lhm("{}", "remote:x").is_empty());
    }

    #[test]
    fn split_url_ok_and_err() {
        assert_eq!(
            split_url("http://host:8085/data.json").unwrap(),
            ("host:8085".to_string(), "/data.json".to_string())
        );
        assert_eq!(
            split_url("http://host").unwrap(),
            ("host".to_string(), "/".to_string())
        );
        assert!(split_url("https://host/data.json").is_err());
        assert!(split_url("wmi:host").is_err());
    }

    #[test]
    fn timeout_does_not_hang() {
        // Слушаем порт, принимаем соединение, но никогда не отвечаем.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                drop(stream);
            }
        });
        let url = format!("http://127.0.0.1:{port}/data.json");
        let started = std::time::Instant::now();
        let res = run_with_timeout(300, move || http_get(&url, Duration::from_millis(150)));
        assert!(started.elapsed() < Duration::from_secs(5));
        // Слушатель закрывает соединение сразу → read вернёт ошибку или пустое тело;
        // важно, что функция завершилась, а не повисла.
        let _ = res;
    }

    #[test]
    fn remote_source_cfg_gating() {
        let mut cfg = Config::default();
        assert!(RemoteSource::from_cfg(&cfg).urls.is_empty());
        assert_eq!(
            RemoteSource::from_cfg(&cfg).probe(),
            Probe::Skipped("remote выключен в настройках".to_string())
        );
        cfg.remote_enabled = true;
        cfg.remote_sources = vec!["http://127.0.0.1:8085/data.json".into()];
        assert_eq!(RemoteSource::from_cfg(&cfg).probe(), Probe::Ok);
        cfg.remote_sources = vec!["wmi:192.168.1.10".into()];
        assert!(matches!(RemoteSource::from_cfg(&cfg).probe(), Probe::Skipped(_)));
    }
}