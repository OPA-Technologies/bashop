//! Instantanés « top » pour les pop-ups de `term_context` (clic sur Net /
//! IO / MEM-CPU) : top 4 processus par CPU, par IO disque, et top 4 interfaces
//! en débit entrant/sortant. Valeurs **temps réel** : double échantillon espacé
//! de 300 ms (via `InstantSrm`, robuste sur les vieux kernels à vDSO bogué).

use crate::temps::InstantSrm as Instant;
use std::time::Duration;

/// Une ligne de top : pid, nom, valeur formatée.
#[derive(Clone, Debug)]
pub struct LigneTop
  {
    pub pid: u32,
    pub nom: String,
    pub valeur: String,
  }

/// Top `limite` processus par %CPU (moyenne sur 300 ms).
pub fn top_cpu(limite: usize) -> Vec<LigneTop>
  {
    let (a, b, ecoule) = deux_echantillons(lire_cpu_proc);
    let mut lignes: Vec<LigneTop> = Vec::new();
    for (pid, nom, t1) in a
      {
        if let Some(t0) = b.iter().find(|(p, _, _)| *p == pid).map(|(_, _, t)| *t)
          {
            let delta = t1.saturating_sub(t0);
            let pct = delta as f64 * 100.0 / (ecoule.as_secs_f64().max(0.001) * CLK_TCK);
            if pct > 0.05
              {
                lignes.push(LigneTop { pid, nom, valeur: format!("{pct:.1}%") });
              }
          }
      }
    lignes.sort_by(|x, y| {
      let px = x.valeur.trim_end_matches('%').parse::<f64>().unwrap_or(0.0);
      let py = y.valeur.trim_end_matches('%').parse::<f64>().unwrap_or(0.0);
      py.partial_cmp(&px).unwrap_or(std::cmp::Ordering::Equal)
    });
    lignes.truncate(limite);
    lignes
  }

/// Top `limite` processus par débit IO disque (octets/s lus+écrits).
pub fn top_io(limite: usize) -> Vec<LigneTop>
  {
    let (a, b, ecoule) = deux_echantillons(lire_io_proc);
    let mut lignes: Vec<LigneTop> = Vec::new();
    for (pid, nom, w1) in a
      {
        if let Some(w0) = b.iter().find(|(p, _, _)| *p == pid).map(|(_, _, w)| *w)
          {
            let delta = w1.saturating_sub(w0);
            let o_s = delta as f64 / ecoule.as_secs_f64().max(0.001);
            if o_s > 0.0
              {
                lignes.push(LigneTop { pid, nom, valeur: format!("{:.1} Ko/s", o_s / 1024.0) });
              }
          }
      }
    lignes.sort_by(|x, y| {
      let px = x.valeur.split(' ').next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
      let py = y.valeur.split(' ').next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
      py.partial_cmp(&px).unwrap_or(std::cmp::Ordering::Equal)
    });
    lignes.truncate(limite);
    lignes
  }

/// Top `limite` interfaces réseau par débit entrant, et par débit sortant.
/// Renvoie (top_in, top_out) avec (nom, débit bit/s formaté).
pub fn top_net(limite: usize) -> (Vec<(String, String)>, Vec<(String, String)>)
  {
    let (a, b, ecoule) = deux_echantillons(lire_net_ifaces);
    let secs = ecoule.as_secs_f64().max(0.001);
    let mut ins: Vec<(String, f64)> = Vec::new();
    let mut outs: Vec<(String, f64)> = Vec::new();
    for (nom, i1, o1) in a
      {
        if let Some((_, i0, o0)) = b.iter().find(|(n, _, _)| *n == nom)
          {
            let di = i1.saturating_sub(*i0) as f64 * 8.0 / secs;
            let do_ = o1.saturating_sub(*o0) as f64 * 8.0 / secs;
            ins.push((nom.clone(), di));
            outs.push((nom, do_));
          }
      }
    let fmt = |v: f64| crate::providers::debit_bits_lisible_pub(v / 8.0);
    ins.sort_by(|x, y| y.1.partial_cmp(&x.1).unwrap_or(std::cmp::Ordering::Equal));
    outs.sort_by(|x, y| y.1.partial_cmp(&x.1).unwrap_or(std::cmp::Ordering::Equal));
    (
      ins.into_iter().take(limite).map(|(n, v)| (n, fmt(v))).collect(),
      outs.into_iter().take(limite).map(|(n, v)| (n, fmt(v))).collect(),
    )
  }

/// Double échantillon d'une fonction de lecture, espacé de 300 ms.
fn deux_echantillons<T, F>(lire: F) -> (Vec<T>, Vec<T>, Duration)
  where F: Fn() -> Vec<T>
  {
    let a = lire();
    let t0 = Instant::now();
    std::thread::sleep(Duration::from_millis(300));
    let b = lire();
    let ecoule = t0.elapsed();
    (a, b, ecoule)
  }

/// Fréquence d'horloge (ticks/s) : 100 sur Linux.
#[cfg(target_os = "linux")]
const CLK_TCK: f64 = 100.0;
#[cfg(not(target_os = "linux"))]
const CLK_TCK: f64 = 100.0;

// ---------- Linux ----------

/// (pid, nom, utime+stime) pour chaque processus — Linux /proc.
#[cfg(target_os = "linux")]
fn lire_cpu_proc() -> Vec<(u32, String, u64)>
  {
    let mut sortie = Vec::new();
    let Ok(entrees) = std::fs::read_dir("/proc") else { return sortie };
    for entree in entrees.flatten()
      {
        let nom_fichier = entree.file_name();
        let Some(pid) = nom_fichier.to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        let Ok(stat) = std::fs::read_to_string(entree.path().join("stat")) else { continue };
        // Le comm est entre parenthèses et peut contenir des espaces : on coupe
        // après la dernière ')'.
        let Some(fin) = stat.rfind(')') else { continue };
        let nom = stat[..fin].split('(').nth(1).unwrap_or("?").to_string();
        let champs: Vec<&str> = stat[fin + 1..].split_whitespace().collect();
        // champs[11] = utime, champs[12] = stime (après le état en champs[0])
        let utime = champs.get(11).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let stime = champs.get(12).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        sortie.push((pid, nom, utime + stime));
      }
    sortie
  }

/// (pid, nom, octets lus+écrits) — Linux /proc/<pid>/io.
#[cfg(target_os = "linux")]
fn lire_io_proc() -> Vec<(u32, String, u64)>
  {
    let mut sortie = Vec::new();
    let Ok(entrees) = std::fs::read_dir("/proc") else { return sortie };
    for entree in entrees.flatten()
      {
        let Some(pid) = entree.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        let Ok(io) = std::fs::read_to_string(entree.path().join("io")) else { continue };
        let mut lus = 0u64;
        let mut ecrits = 0u64;
        for ligne in io.lines()
          {
            if let Some(v) = ligne.strip_prefix("read_bytes: ")
              {
                lus = v.trim().parse().unwrap_or(0);
              }
            if let Some(v) = ligne.strip_prefix("write_bytes: ")
              {
                ecrits = v.trim().parse().unwrap_or(0);
              }
          }
        let Ok(stat) = std::fs::read_to_string(entree.path().join("stat")) else { continue };
        let Some(fin) = stat.rfind(')') else { continue };
        let nom = stat[..fin].split('(').nth(1).unwrap_or("?").to_string();
        sortie.push((pid, nom, lus + ecrits));
      }
    sortie
  }

/// (interface, octets reçus, octets émis) — Linux /proc/net/dev.
#[cfg(target_os = "linux")]
fn lire_net_ifaces() -> Vec<(String, u64, u64)>
  {
    let Ok(contenu) = std::fs::read_to_string("/proc/net/dev") else { return Vec::new() };
    crate::providers::parse_reseau_par_interface(&contenu)
  }

// ---------- FreeBSD ----------

#[cfg(target_os = "freebsd")]
fn lire_cpu_proc() -> Vec<(u32, String, u64)>
  {
    // ps : pid, %cpu cumulé ; on fera un delta via deux échantillons.
    let Ok(sortie) = std::process::Command::new("ps").args(["-axo", "pid=,pcpu=,comm="]).output() else
      {
        return Vec::new();
      };
    let mut v = Vec::new();
    for ligne in String::from_utf8_lossy(&sortie.stdout).lines()
      {
        let champs: Vec<&str> = ligne.split_whitespace().collect();
        if champs.len() >= 3
          {
            if let (Ok(pid), Ok(pct)) = (champs[0].parse::<u32>(), champs[1].parse::<f64>())
              {
                // pcpu est un % cumulé depuis le boot : on le convertit en
                // "ticks" arbitraires pour le delta (× 1000).
                v.push((pid, champs[2..].join(" "), (pct * 10.0) as u64));
              }
          }
      }
    v
  }

#[cfg(target_os = "freebsd")]
fn lire_io_proc() -> Vec<(u32, String, u64)>
  {
    // Pas de /proc : on retombe sur les compteurs globaux (pas de détail par pid).
    Vec::new()
  }

#[cfg(target_os = "freebsd")]
fn lire_net_ifaces() -> Vec<(String, u64, u64)>
  {
    let Ok(sortie) = std::process::Command::new("netstat").args(["-ibn"]).output() else
      {
        return Vec::new();
      };
    crate::providers::parse_netstat_ib_par_interface(&String::from_utf8_lossy(&sortie.stdout))
  }

// ---------- autres OS ----------

#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
fn lire_cpu_proc() -> Vec<(u32, String, u64)> { Vec::new() }
#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
fn lire_io_proc() -> Vec<(u32, String, u64)> { Vec::new() }
#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
fn lire_net_ifaces() -> Vec<(String, u64, u64)> { Vec::new() }

#[cfg(test)]
mod tests
  {
    use super::*;

    #[test]
    fn top_cpu_ne_panique_pas_et_respecte_la_limite()
      {
        let t = top_cpu(4);
        assert!(t.len() <= 4);
      }

    #[test]
    fn top_net_retourne_deux_listes()
      {
        let (i, o) = top_net(4);
        assert!(i.len() <= 4 && o.len() <= 4);
      }
  }
