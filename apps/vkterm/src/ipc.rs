//! La CLI (`vkterm2 CARPETA`) habla con la app por un socket Unix del usuario (0600).
//! Solo se puede pedir abrir una carpeta: nada destructivo llega por aquí (S2 de la
//! auditoría). El panel de origen lo identifica `VKTERM2_PANE`, que no prueba que el
//! proceso sea de confianza: por eso no hay más órdenes.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Request {
    pub pane: Option<u64>,
    pub path: PathBuf,
}

pub type Queue = Arc<Mutex<Vec<Request>>>;

/// Escucha en `path`. Falla si ya hay otra app escuchando.
pub fn serve(path: &Path, queue: Queue, wake: Arc<dyn Fn() + Send + Sync>) -> std::io::Result<()> {
    if path.exists() {
        if UnixStream::connect(path).is_ok() {
            return Err(std::io::Error::new(std::io::ErrorKind::AddrInUse, "ya hay un vkTERM 2 escuchando"));
        }
        std::fs::remove_file(path)?;
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let listener = UnixListener::bind(path)?;
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    std::thread::Builder::new().name("ipc".into()).spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut conn) = conn else { continue };
            let _ = conn.set_read_timeout(Some(Duration::from_secs(2)));
            let mut line = String::new();
            let ok = BufReader::new((&conn).take_limited()).read_line(&mut line).is_ok();
            let reply = match (ok, serde_json::from_str::<Request>(line.trim())) {
                (true, Ok(req)) if req.path.is_absolute() && req.path.is_dir() => {
                    queue.lock().unwrap().push(req);
                    wake();
                    "ok\n"
                }
                _ => "error\n",
            };
            let _ = conn.write_all(reply.as_bytes());
        }
    })?;
    Ok(())
}

trait TakeLimited {
    fn take_limited(self) -> std::io::Take<Self>
    where
        Self: Sized;
}

impl<R: std::io::Read> TakeLimited for R {
    fn take_limited(self) -> std::io::Take<Self> {
        std::io::Read::take(self, 64 * 1024)
    }
}

pub fn send(path: &Path, req: &Request) -> std::io::Result<()> {
    let mut s = UnixStream::connect(path)?;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut msg = serde_json::to_string(req).map_err(std::io::Error::other)?;
    msg.push('\n');
    s.write_all(msg.as_bytes())?;
    let mut reply = String::new();
    BufReader::new(s).read_line(&mut reply)?;
    if reply.trim() == "ok" { Ok(()) } else { Err(std::io::Error::other("la app rechazó la petición")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peticion_de_ida_y_vuelta() {
        let dir = std::env::temp_dir().join(format!("vkterm2-ipc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("s.sock");
        let q: Queue = Default::default();
        serve(&sock, q.clone(), Arc::new(|| {})).unwrap();
        assert!(serve(&sock, q.clone(), Arc::new(|| {})).is_err(), "una sola app escucha");
        let req = Request { pane: Some(7), path: dir.clone() };
        send(&sock, &req).unwrap();
        assert_eq!(q.lock().unwrap().as_slice(), &[req]);
        assert!(send(&sock, &Request { pane: None, path: PathBuf::from("relativa") }).is_err());
        let mode = std::fs::metadata(&sock).map(|m| std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o777).unwrap();
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_dir_all(dir);
    }
}
