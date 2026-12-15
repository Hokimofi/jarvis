//! Programas locais (whisper.cpp, llama.cpp, Piper) como processos filhos sob demanda:
//! nada fica residente; cada processo entra num Job Object com KILL_ON_JOB_CLOSE, então morre
//! junto com o JARVIS mesmo em queda; e fecha sozinho após ociosidade.

use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE};

/// Ociosidade padrão antes de fechar um programa local (spec: descarregar após ociosidade).
pub const IDLE: Duration = Duration::from_secs(5 * 60);

/// whisper.cpp e afins não abrem caminhos com acento (medido em 14/12/2026).
pub fn ascii_path(p: &Path) -> Result<(), String> {
    match p.to_str() {
        Some(s) if s.is_ascii() => Ok(()),
        _ => Err(format!(
            "O caminho \"{}\" tem acento ou caractere especial; os programas locais não conseguem abri-lo.",
            p.display()
        )),
    }
}

/// Porta TCP livre em 127.0.0.1 (o sistema escolhe).
pub fn free_port() -> std::io::Result<u16> {
    Ok(std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

struct Job(HANDLE);

impl Job {
    fn new() -> Result<Self, String> {
        let h = unsafe { CreateJobObjectW(None, None) }.map_err(|e| e.message().to_string())?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        unsafe {
            SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        }
        .map_err(|e| e.message().to_string())?;
        Ok(Job(h))
    }

    fn assign(&self, pid: u32) -> Result<(), String> {
        let p = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, false, pid) }.map_err(|e| e.message().to_string())?;
        let r = unsafe { AssignProcessToJobObject(self.0, p) };
        unsafe {
            let _ = CloseHandle(p);
        }
        r.map_err(|e| e.message().to_string())
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // Fechar o último handle do Job encerra todos os processos dele.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

// O handle do Job só é usado para atribuir e fechar.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

/// Um programa local em execução. Descartar encerra o processo (e os filhos dele).
pub struct Running {
    child: Child,
    _job: Job,
    pub port: u16,
    /// Chave exigida pelo servidor (vazia se não usa).
    pub key: String,
    last_use: Instant,
}

impl Running {
    pub fn start(mut cmd: Command, port: u16) -> Result<Self, String> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let job = Job::new()?;
        let child = cmd.creation_flags(CREATE_NO_WINDOW).spawn().map_err(|e| format!("Não consegui iniciar o programa local: {e}"))?;
        if let Err(e) = job.assign(child.id()) {
            let mut c = child;
            let _ = c.kill();
            return Err(format!("Não consegui isolar o programa local: {e}"));
        }
        Ok(Self { child, _job: job, port, key: String::new(), last_use: Instant::now() })
    }

    pub fn touch(&mut self) {
        self.last_use = Instant::now();
    }

    pub fn idle_for(&self, now: Instant) -> Duration {
        now.duration_since(self.last_use)
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caminhos_com_acento_sao_recusados_com_explicacao() {
        assert!(ascii_path(Path::new(r"C:\Users\Nome\AppData\Roaming\JARVIS\local")).is_ok());
        let e = ascii_path(Path::new(r"C:\PROJETOS\Projetos Aleatórios\x")).unwrap_err();
        assert!(e.contains("acento"));
    }

    #[test]
    fn porta_livre() {
        let p = free_port().unwrap();
        assert!(p > 0);
    }

    fn exists(pid: u32) -> bool {
        unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }.map(|h| unsafe { CloseHandle(h) }.is_ok()).unwrap_or(false)
            && Command::new("tasklist")
                .args(["/FI", &format!("PID eq {pid}"), "/NH"])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).contains(&pid.to_string()))
                .unwrap_or(false)
    }

    #[test]
    fn descartar_encerra_o_processo_e_ociosidade_e_medida() {
        let mut c = Command::new("ping");
        c.args(["-n", "30", "127.0.0.1"]);
        let mut r = Running::start(c, 0).unwrap();
        let pid = r.pid();
        assert!(r.alive());
        assert!(r.idle_for(Instant::now() + Duration::from_secs(3)) >= Duration::from_secs(3));
        r.touch();
        drop(r);
        std::thread::sleep(Duration::from_millis(300));
        assert!(!exists(pid), "processo {pid} ainda vivo");
    }
}
