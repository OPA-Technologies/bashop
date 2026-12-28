//! Pop-up « OS » de `term_stat` : détails OS, hardware et systèmes de fichiers.

/// Lignes du détail système pour la pop-up (OS + HW + FS).
pub fn lignes_detail_systeme() -> Vec<String>
  {
    let mut lignes = Vec::new();
    lignes.push("── Système d'exploitation ──".to_string());
    lignes.extend(lignes_os());
    lignes.push(String::new());
    lignes.push("── Matériel ──".to_string());
    lignes.extend(lignes_hw());
    lignes.push(String::new());
    lignes.push("── Systèmes de fichiers ──".to_string());
    lignes.extend(lignes_fs());
    lignes
  }

fn lignes_os() -> Vec<String>
  {
    let mut v = Vec::new();
    #[cfg(target_os = "linux")]
      {
        if let Ok(contenu) = std::fs::read_to_string("/etc/os-release")
          {
            let get = |cle: &str| contenu.lines().find_map(|l| l.strip_prefix(cle).map(|s| s.trim_matches('"').to_string())).unwrap_or_default();
            v.push(format!("OS        : {}", get("PRETTY_NAME")));
            v.push(format!("ID        : {}", get("ID")));
            v.push(format!("Version   : {}", get("VERSION_ID")));
          }
        if let Ok(sortie) = std::process::Command::new("uname").arg("-sr").output()
          {
            v.push(format!("Noyau     : {}", String::from_utf8_lossy(&sortie.stdout).trim()));
          }
        if let Ok(s) = std::fs::read_to_string("/proc/sys/kernel/osrelease")
          {
            v.push(format!("Noyau     : Linux {}", s.trim()));
          }
        if let Ok(s) = std::fs::read_to_string("/proc/sys/kernel/ostype")
          {
            v.push(format!("Système   : {}", s.trim()));
          }
      }
    #[cfg(target_os = "freebsd")]
      {
        let s = |nom: &str| std::process::Command::new("sysctl").args(["-n", nom]).output().ok()
          .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        v.push(format!("OS        : FreeBSD {}", s("kern.osrelease")));
        v.push(format!("Noyau     : {}", s("kern.version").lines().next().unwrap_or("").to_string()));
      }
    if v.is_empty()
      {
        v.push(format!("OS        : {} {}", std::env::consts::OS, std::env::consts::ARCH));
      }
    v
  }

fn lignes_hw() -> Vec<String>
  {
    let mut v = Vec::new();
    #[cfg(target_os = "linux")]
      {
        if let Ok(cpu) = std::fs::read_to_string("/proc/cpuinfo")
          {
            let modele = cpu.lines().find_map(|l| l.strip_prefix("model name").and_then(|s| s.split(':').nth(1)).map(|s| s.trim().to_string())).unwrap_or_default();
            let nb = cpu.matches("processor").count();
            v.push(format!("CPU       : {} ({} cœurs)", modele, nb));
          }
        if let Ok(mem) = std::fs::read_to_string("/proc/meminfo")
          {
            let total = mem.lines().find_map(|l| l.strip_prefix("MemTotal:").and_then(|s| s.split_whitespace().next()?.parse::<u64>().ok())).unwrap_or(0);
            v.push(format!("RAM       : {:.1} Go", total as f64 / 1_048_576.0));
          }
        if let Ok(parts) = std::fs::read_to_string("/proc/partitions")
          {
            for l in parts.lines().skip(2)
              {
                let c: Vec<&str> = l.split_whitespace().collect();
                if c.len() >= 4
                  {
                    if let Ok(ko) = c[2].parse::<u64>()
                      {
                        if ko > 1_048_576
                          {
                            v.push(format!("Disque    : /dev/{} ({:.1} Go)", c[3], ko as f64 / 1_048_576.0));
                          }
                      }
                  }
              }
          }
      }
    #[cfg(target_os = "freebsd")]
      {
        let s = |nom: &str| std::process::Command::new("sysctl").args(["-n", nom]).output().ok()
          .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        v.push(format!("CPU       : {} ({} cœurs)", s("hw.model"), s("hw.ncpu")));
        if let Some(phys) = crate::providers::sysctl_entier_pub("hw.physmem")
          {
            v.push(format!("RAM       : {:.1} Go", phys as f64 / (1u64 << 30) as f64));
          }
      }
    if v.is_empty()
      {
        v.push("Détails hardware indisponibles.".to_string());
      }
    v
  }

fn lignes_fs() -> Vec<String>
  {
    let mut v = Vec::new();
    // statvfs via df si dispo, sinon /proc/mounts + statfs manuel.
    #[cfg(target_os = "linux")]
      {
        if let Ok(sortie) = std::process::Command::new("df").args(["-hT", "--output=source,fstype,size,used,avail,pcent,target"]).output()
          {
            for l in String::from_utf8_lossy(&sortie.stdout).lines().skip(1)
              {
                v.push(l.trim().to_string());
              }
          }
      }
    #[cfg(target_os = "freebsd")]
      {
        if let Ok(sortie) = std::process::Command::new("df").args(["-hT"]).output()
          {
            for l in String::from_utf8_lossy(&sortie.stdout).lines().skip(1)
              {
                v.push(l.trim().to_string());
              }
          }
      }
    if v.is_empty()
      {
        v.push("Montages indisponibles.".to_string());
      }
    v
  }

#[cfg(test)]
mod tests
  {
    use super::*;

    #[test]
    fn le_detail_systeme_produit_des_lignes()
      {
        let l = lignes_detail_systeme();
        assert!(l.len() >= 4);
        assert!(l.iter().any(|l| l.contains("Système")));
        assert!(l.iter().any(|l| l.contains("Matériel")));
        assert!(l.iter().any(|l| l.contains("fichiers")));
      }
  }
