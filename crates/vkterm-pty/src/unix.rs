use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use rustix::fs::{Mode, OFlags};
use rustix::process::{Pid, Signal};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{self, OptionalActions, Winsize};

use crate::{PtySize, SpawnOptions, TerminateReport};

pub struct Pty {
    master: OwnedFd,
    child: Child,
    tty: String,
    status: Option<ExitStatus>,
}

pub struct PtyReader(File);
pub struct PtyWriter(File);

impl Read for PtyReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.0.read(buf) {
            // Al cerrarse el último descriptor del esclavo, el maestro devuelve EIO
            // (macOS y Linux): es el fin del flujo, no un error.
            Err(e) if e.raw_os_error() == Some(libc::EIO) => Ok(0),
            r => r,
        }
    }
}

impl Write for PtyWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

fn winsize(s: PtySize) -> Winsize {
    Winsize { ws_row: s.rows, ws_col: s.cols, ws_xpixel: s.px_width, ws_ypixel: s.px_height }
}

impl Pty {
    pub fn spawn(opts: &SpawnOptions) -> io::Result<Pty> {
        // macOS no acepta O_CLOEXEC en posix_openpt: se pone después con fcntl.
        #[cfg(target_os = "macos")]
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY)?;
        #[cfg(not(target_os = "macos"))]
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC)?;
        rustix::io::fcntl_setfd(&master, rustix::io::FdFlags::CLOEXEC)?;
        grantpt(&master)?;
        unlockpt(&master)?;
        let name = ptsname(&master, Vec::new())?;
        let tty = name.to_string_lossy().into_owned();
        let slave = rustix::fs::open(name.as_c_str(), OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC, Mode::empty())?;
        termios::tcsetwinsize(&master, winsize(opts.size))?;
        // UTF-8 en la disciplina de línea: el retroceso borra caracteres completos.
        if let Ok(mut t) = termios::tcgetattr(&slave) {
            t.input_modes |= termios::InputModes::IUTF8;
            let _ = termios::tcsetattr(&slave, OptionalActions::Now, &t);
        }

        let mut cmd = Command::new(&opts.program);
        cmd.args(&opts.args)
            .env_clear()
            .envs(opts.final_env())
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave));
        if let Some(dir) = &opts.cwd {
            cmd.current_dir(dir);
        }
        // Solo llamadas al sistema seguras tras fork: nueva sesión y terminal de control.
        unsafe {
            cmd.pre_exec(|| {
                rustix::process::setsid()?;
                rustix::process::ioctl_tiocsctty(BorrowedFd::borrow_raw(0))?;
                Ok(())
            });
        }
        let child = cmd.spawn()?;
        Ok(Pty { master, child, tty, status: None })
    }

    pub fn reader(&self) -> io::Result<PtyReader> {
        Ok(PtyReader(File::from(self.master.try_clone()?)))
    }

    pub fn writer(&self) -> io::Result<PtyWriter> {
        Ok(PtyWriter(File::from(self.master.try_clone()?)))
    }

    pub fn resize(&self, size: PtySize) -> io::Result<()> {
        termios::tcsetwinsize(&self.master, winsize(size))?;
        Ok(())
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// La sesión del panel: el hijo hizo `setsid()`, así que es su pid.
    pub fn session_id(&self) -> u32 {
        self.child.id()
    }

    pub fn tty_name(&self) -> &str {
        &self.tty
    }

    /// El grupo de procesos en primer plano del terminal del panel.
    pub fn foreground_pgrp(&self) -> Option<u32> {
        termios::tcgetpgrp(&self.master).ok().map(|p| p.as_raw_nonzero().get() as u32)
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        if self.status.is_none() {
            self.status = self.child.try_wait()?;
        }
        Ok(self.status)
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        if let Some(s) = self.status {
            return Ok(s);
        }
        let s = self.child.wait()?;
        self.status = Some(s);
        Ok(s)
    }

    pub fn master_fd(&self) -> i32 {
        self.master.as_fd().as_raw_fd()
    }

    /// Cierre de un panel: SIGHUP (+SIGCONT) a cada grupo de la sesión, espera y SIGKILL
    /// a lo que quede. Recoge al hijo directo.
    pub fn terminate(&mut self, grace: Duration) -> TerminateReport {
        let start = Instant::now();
        let sid = self.session_id();
        let mut report = TerminateReport { initial: session_processes(sid), ..Default::default() };
        let mut groups: Vec<u32> = report.initial.iter().filter_map(|p| pgid_of(*p)).collect();
        groups.extend(self.foreground_pgrp());
        groups.push(sid);
        groups.sort_unstable();
        groups.dedup();
        for g in &groups {
            signal_group(*g, Signal::HUP);
            signal_group(*g, Signal::CONT);
        }
        let deadline = start + grace;
        loop {
            let _ = self.try_wait();
            let alive = session_processes(sid);
            if alive.is_empty() || Instant::now() >= deadline {
                break;
            }
            sleep(Duration::from_millis(20));
        }
        for p in session_processes(sid) {
            if let Some(pid) = Pid::from_raw(p as i32) {
                let _ = rustix::process::kill_process(pid, Signal::KILL);
                report.killed.push(p);
            }
        }
        let _ = self.wait();
        let settle = Instant::now() + Duration::from_millis(500);
        while !session_processes(sid).is_empty() && Instant::now() < settle {
            sleep(Duration::from_millis(10));
        }
        report.survivors = session_processes(sid);
        report.elapsed = start.elapsed();
        report
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        if self.try_wait().ok().flatten().is_none() {
            self.terminate(Duration::from_millis(500));
        }
    }
}

fn signal_group(pgid: u32, sig: Signal) {
    if let Some(pid) = Pid::from_raw(pgid as i32) {
        let _ = rustix::process::kill_process_group(pid, sig);
    }
}

fn pgid_of(pid: u32) -> Option<u32> {
    let p = Pid::from_raw(pid as i32)?;
    rustix::process::getpgid(Some(p)).ok().map(|g| g.as_raw_nonzero().get() as u32)
}

/// ¿Existe el proceso y no es un zombi?
pub fn process_alive(pid: u32) -> bool {
    let Some(p) = Pid::from_raw(pid as i32) else { return false };
    rustix::process::test_kill_process(p).is_ok() && !is_zombie(pid)
}

#[cfg(target_os = "macos")]
fn is_zombie(pid: u32) -> bool {
    bsdinfo(pid).is_some_and(|i| i.pbi_status == 5 /* SZOMB */)
}

#[cfg(target_os = "macos")]
fn bsdinfo(pid: u32) -> Option<libc::proc_bsdinfo> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    let n = unsafe { libc::proc_pidinfo(pid as i32, libc::PROC_PIDTBSDINFO, 0, &mut info as *mut _ as *mut libc::c_void, size) };
    (n == size).then_some(info)
}

/// Procesos vivos (no zombis) cuya sesión es `sid`.
#[cfg(target_os = "macos")]
pub fn session_processes(sid: u32) -> Vec<u32> {
    let n = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if n <= 0 {
        return Vec::new();
    }
    let mut pids = vec![0i32; n as usize + 64];
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr() as *mut libc::c_void, (pids.len() * 4) as i32) };
    pids.truncate(n.max(0) as usize);
    pids.into_iter()
        .filter(|&p| p > 0)
        .map(|p| p as u32)
        .filter(|&p| {
            let Some(pid) = Pid::from_raw(p as i32) else { return false };
            matches!(rustix::process::getsid(Some(pid)), Ok(s) if s.as_raw_nonzero().get() as u32 == sid) && !is_zombie(p)
        })
        .collect()
}

#[cfg(not(target_os = "macos"))]
fn is_zombie(pid: u32) -> bool {
    stat_fields(pid).is_some_and(|f| f.first().map(String::as_str) == Some("Z"))
}

/// Campos de `/proc/<pid>/stat` a partir del estado (el nombre puede tener espacios).
#[cfg(not(target_os = "macos"))]
fn stat_fields(pid: u32) -> Option<Vec<String>> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest = &s[s.rfind(')')? + 2..];
    Some(rest.split_whitespace().map(String::from).collect())
}

/// Procesos vivos (no zombis) cuya sesión es `sid` (campo 6 de `/proc/<pid>/stat`).
#[cfg(not(target_os = "macos"))]
pub fn session_processes(sid: u32) -> Vec<u32> {
    let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
    dir.filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u32>().ok())
        .filter(|&p| stat_fields(p).is_some_and(|f| f.first().map(String::as_str) != Some("Z") && f.get(3).and_then(|s| s.parse::<u32>().ok()) == Some(sid)))
        .collect()
}
