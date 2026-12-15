//! Monitor do PC, só leitura: RAM, processador, disco, placa de vídeo e programas que mais usam memória.

use std::collections::HashMap;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snapshot {
    pub ram_total_gb: f64,
    pub ram_used_gb: f64,
    pub cpu_pct: f64,
    pub disk_free_gb: f64,
    pub disk_total_gb: f64,
    /// (usada MB, total MB, uso %), se houver `nvidia-smi`.
    pub gpu: Option<(u64, u64, u64)>,
    /// Programas que mais usam memória (processos de mesmo nome somados), em MB.
    pub top: Vec<(String, u64)>,
}

/// Soma por nome (o navegador são dezenas de processos) e devolve os maiores.
fn top_by_name(procs: impl IntoIterator<Item = (String, u64)>, n: usize) -> Vec<(String, u64)> {
    let mut sum: HashMap<String, u64> = HashMap::new();
    for (name, bytes) in procs {
        let name = name.trim_end_matches(".exe").trim_end_matches(".EXE").to_string();
        *sum.entry(name).or_default() += bytes;
    }
    let mut out: Vec<(String, u64)> = sum.into_iter().map(|(k, v)| (k, v / 1_048_576)).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    out.truncate(n);
    out
}

fn br(x: f64) -> String {
    format!("{x:.1}").replace('.', ",")
}

/// Resposta falada.
pub fn describe(s: &Snapshot) -> String {
    let mut out = format!(
        "Memória: {} de {} gigas em uso. Processador em {:.0}%. Disco C com {:.0} gigas livres de {:.0}.",
        br(s.ram_used_gb),
        br(s.ram_total_gb),
        s.cpu_pct,
        s.disk_free_gb,
        s.disk_total_gb
    );
    if let Some((used, total, load)) = s.gpu {
        out.push_str(&format!(" Placa de vídeo em {load}%, com {} de {} gigas.", br(used as f64 / 1024.0), br(total as f64 / 1024.0)));
    }
    if !s.top.is_empty() {
        let names: Vec<String> = s.top.iter().map(|(n, mb)| format!("{n} ({} gigas)", br(*mb as f64 / 1024.0))).collect();
        out.push_str(&format!(" Quem mais usa memória: {}.", names.join(", ")));
    }
    out
}

/// O pedido é sobre o estado do PC? Só frases curtas que **começam** perguntando isso, para não
/// engolir perguntas como "vale a pena comprar memória RAM?".
pub fn is_status_question(text: &str) -> bool {
    let t = crate::audio::resolve::fold(text);
    let t = t.strip_prefix("ei jarvis ").or_else(|| t.strip_prefix("jarvis ")).unwrap_or(&t);
    const ASKS: [&str; 22] = [
        "quanto de ram", "quanta ram", "quanto de memoria", "quanta memoria", "qual o uso de memoria", "qual o uso da memoria",
        "qual o uso da cpu", "qual o uso do processador", "uso de memoria", "uso da cpu", "uso do processador",
        "como esta o pc", "como ta o pc", "como esta o computador", "como ta o computador", "quanto espaco no disco",
        "quanto espaco em disco", "quanto tem de espaco", "o que esta pesando no pc", "o que ta pesando no pc",
        "qual o uso da placa de video", "status do pc",
    ];
    t.split_whitespace().count() <= 10 && ASKS.iter().any(|a| t.starts_with(a))
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows::core::w;
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows::Win32::System::Threading::GetSystemTimes;

    fn times() -> Option<(u64, u64)> {
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
        let n = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        // O tempo de kernel já inclui o ocioso.
        Some((n(idle), n(kernel) + n(user)))
    }

    fn gpu() -> Option<(u64, u64, u64)> {
        use std::os::windows::process::CommandExt;
        let out = std::process::Command::new("nvidia-smi")
            .args(["--query-gpu=memory.used,memory.total,utilization.gpu", "--format=csv,noheader,nounits"])
            .creation_flags(0x0800_0000)
            .output()
            .ok()?;
        let line = String::from_utf8_lossy(&out.stdout).lines().next()?.to_string();
        let mut it = line.split(',').map(|x| x.trim().parse::<u64>().ok());
        Some((it.next()??, it.next()??, it.next()??))
    }

    pub fn snapshot() -> Snapshot {
        let mut s = Snapshot::default();
        let mut mem = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if unsafe { GlobalMemoryStatusEx(&mut mem) }.is_ok() {
            s.ram_total_gb = mem.ullTotalPhys as f64 / 1_073_741_824.0;
            s.ram_used_gb = (mem.ullTotalPhys - mem.ullAvailPhys) as f64 / 1_073_741_824.0;
        }
        let a = times();
        std::thread::sleep(Duration::from_millis(500));
        if let (Some((i0, t0)), Some((i1, t1))) = (a, times())
            && t1 > t0
        {
            s.cpu_pct = 100.0 * (1.0 - (i1 - i0) as f64 / (t1 - t0) as f64);
        }
        let (mut free, mut total) = (0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(w!("C:\\"), Some(&mut free), Some(&mut total), None) }.is_ok() {
            s.disk_free_gb = free as f64 / 1_073_741_824.0;
            s.disk_total_gb = total as f64 / 1_073_741_824.0;
        }
        s.gpu = gpu();
        let procs = crate::diagnostics::win::process_table()
            .into_iter()
            .filter_map(|(pid, _, name)| crate::diagnostics::win::private_bytes(pid).map(|b| (name, b)));
        s.top = top_by_name(procs, 3);
        s
    }
}

#[cfg(windows)]
pub use win::snapshot;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soma_processos_de_mesmo_nome() {
        let mb = |x: u64| x * 1_048_576;
        let t = top_by_name([("chrome.exe".into(), mb(300)), ("jogo.exe".into(), mb(500)), ("chrome.exe".into(), mb(400))], 2);
        assert_eq!(t, vec![("chrome".to_string(), 700), ("jogo".to_string(), 500)]);
    }

    #[test]
    fn resposta_e_perguntas() {
        let s = Snapshot { ram_total_gb: 16.0, ram_used_gb: 7.25, cpu_pct: 12.4, disk_free_gb: 277.0, disk_total_gb: 931.0, gpu: Some((1024, 12288, 5)), top: vec![("chrome".into(), 2048)] };
        let d = describe(&s);
        assert!(d.contains("7,2 de 16,0 gigas") || d.contains("7,3 de 16,0 gigas"), "{d}");
        assert!(d.contains("12%") && d.contains("chrome (2,0 gigas)") && d.contains("12,0 gigas"));
        assert!(is_status_question("Jarvis, quanto de RAM tá usando?"));
        assert!(is_status_question("como tá o PC"));
        assert!(!is_status_question("abre a memória do projeto"));
        assert!(!is_status_question("como reduzir o uso de memória do Chrome?"));
        assert!(!is_status_question("vale a pena comprar memória RAM?"));
    }

    #[cfg(windows)]
    #[test]
    fn leitura_real_faz_sentido() {
        let s = snapshot();
        assert!(s.ram_total_gb > 1.0 && s.ram_used_gb > 0.0 && s.ram_used_gb < s.ram_total_gb);
        assert!((0.0..=100.0).contains(&s.cpu_pct) && s.disk_total_gb > 1.0 && !s.top.is_empty());
    }
}
