//! Vigilante mínimo (§6.5 de la auditoría).
//!
//! La app lo lanza al arrancar, en su propia sesión, con una tubería en su entrada. Por
//! ella le dice qué sesiones de panel vigilar (`watch <sid>`) y cuáles ya cerró ella
//! (`forget <sid>`). Si la tubería se cierra —la app terminó, de forma normal o por
//! `kill -9`— el vigilante termina lo que quede de esas sesiones y sale. No guarda PTY,
//! ni estado, ni sesiones: no es un servidor.
//!
//! Límites (documentados, no escondidos): un proceso que se escapa a propósito con doble
//! fork + `setsid` deja de pertenecer a la sesión y queda fuera; si se matan a la vez la
//! app y el vigilante, no hay garantía. En Windows no hace falta: el Job Object con
//! `KILL_ON_JOB_CLOSE` lo hace el sistema.

use std::io::{self, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::Duration;

pub struct Reaper {
    child: Child,
    stdin: ChildStdin,
}

impl Reaper {
    /// Lanza el vigilante. `log` recibe su registro (o se descarta).
    pub fn spawn(exe: &Path, log: Option<&Path>) -> io::Result<Reaper> {
        let mut cmd = Command::new(exe);
        cmd.stdin(Stdio::piped()).stdout(Stdio::null());
        match log {
            Some(p) => {
                cmd.arg("--log").arg(p).stderr(Stdio::null());
            }
            None => {
                cmd.stderr(Stdio::null());
            }
        }
        #[cfg(unix)]
        unsafe {
            use std::os::unix::process::CommandExt;
            // Sesión propia: no recibe las señales del terminal desde el que se lanzó la app.
            cmd.pre_exec(|| {
                rustix::process::setsid()?;
                Ok(())
            });
        }
        let mut child = cmd.spawn()?;
        let stdin = child.stdin.take().expect("stdin del vigilante");
        Ok(Reaper { child, stdin })
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn watch(&mut self, sid: u32) -> io::Result<()> {
        writeln!(self.stdin, "watch {sid}")?;
        self.stdin.flush()
    }

    pub fn forget(&mut self, sid: u32) -> io::Result<()> {
        writeln!(self.stdin, "forget {sid}")?;
        self.stdin.flush()
    }

    /// Cierre normal de la app: cierra la tubería y espera a que el vigilante salga.
    pub fn shutdown(mut self) -> io::Result<()> {
        drop(self.stdin);
        self.child.wait().map(|_| ())
    }
}

/// Resultado de limpiar las sesiones tras la muerte de la app.
#[derive(Debug, Default)]
pub struct Cleanup {
    pub found: Vec<(u32, Vec<u32>)>,
    pub killed: Vec<u32>,
    pub survivors: Vec<u32>,
    pub elapsed: Duration,
}

/// SIGHUP + SIGCONT a cada proceso de las sesiones, espera y SIGKILL a lo que quede.
#[cfg(unix)]
pub fn cleanup_sessions(sids: &[u32], grace: Duration) -> Cleanup {
    use rustix::process::{Pid, Signal, kill_process};
    use std::time::Instant;
    use vkterm_pty::session_processes;
    let start = Instant::now();
    let mut c = Cleanup::default();
    for &sid in sids {
        let procs = session_processes(sid);
        for &p in &procs {
            if let Some(pid) = Pid::from_raw(p as i32) {
                let _ = kill_process(pid, Signal::HUP);
                let _ = kill_process(pid, Signal::CONT);
            }
        }
        c.found.push((sid, procs));
    }
    let all = |sids: &[u32]| sids.iter().flat_map(|s| session_processes(*s)).collect::<Vec<_>>();
    while !all(sids).is_empty() && start.elapsed() < grace {
        std::thread::sleep(Duration::from_millis(20));
    }
    for p in all(sids) {
        if let Some(pid) = Pid::from_raw(p as i32) {
            let _ = kill_process(pid, Signal::KILL);
            c.killed.push(p);
        }
    }
    let settle = Instant::now() + Duration::from_millis(500);
    while !all(sids).is_empty() && Instant::now() < settle {
        std::thread::sleep(Duration::from_millis(10));
    }
    c.survivors = all(sids);
    c.elapsed = start.elapsed();
    c
}

#[cfg(windows)]
pub fn cleanup_sessions(_sids: &[u32], _grace: Duration) -> Cleanup {
    Cleanup::default()
}
