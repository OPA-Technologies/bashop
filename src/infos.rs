//! Pop-up « Système » de `term_stat` (clic ligne 0) : détail de l'OS, du
//! matériel (CPU/RAM), des **disques et leurs partitions** (distinct des
//! systèmes de fichiers montés), des **FS montées sur périphérique bloc**
//! (`/dev/…`) et des montages virtuels.

/// Lignes du détail système pour la pop-up.
pub fn lignes_detail_systeme() -> Vec<String>
  {
    let mut lignes = Vec::new();
    lignes.push("── Système d'exploitation ──".to_string());
    lignes.extend(lignes_os());
    lignes.push(String::new());
    lignes.push("── Matériel ──".to_string());
    lignes.extend(lignes_hw());
    lignes.push(String::new());
    lignes.push("── Disques et partitions ──".to_string());
    lignes.extend(lignes_disques());
    lignes.push(String::new());
    lignes.push("── Systèmes de fichiers (/dev) ──".to_string());
    lignes.extend(lignes_fs(true));
    lignes.push(String::new());
    lignes.push("── Montages virtuels ──".to_string());
    lignes.extend(lignes_fs(false));
    lignes
  }

fn lignes_os() -> Vec<String>
  {
    let mut v = Vec::new();
    #[cfg(target_os = "linux")]
      {
        if let Ok(contenu) = std::fs::read_to_string("/etc/os-release")
          {
            let get = |cle: &str| {
              contenu
                .lines()
                .find_map(|l| l.strip_prefix(cle).and_then(|r| r.strip_prefix('=')))
                .map(|s| s.trim_matches('"').to_string())
                .unwrap_or_default()
            };
            v.push(format!("OS      : {}", get("PRETTY_NAME")));
            v.push(format!("ID      : {} {}", get("ID"), get("VERSION_ID")));
          }
        if let Ok(sortie) = std::process::Command::new("uname").arg("-sr").output()
          {
            v.push(format!("Noyau   : {}", String::from_utf8_lossy(&sortie.stdout).trim()));
          }
        v.push(format!("Machine : {}", std::env::consts::ARCH));
      }
    #[cfg(target_os = "freebsd")]
      {
        let s = |nom: &str| std::process::Command::new("sysctl").args(["-n", nom]).output().ok()
          .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        v.push(format!("OS      : FreeBSD {}", s("kern.osrelease")));
        v.push(format!("Noyau   : {}", s("kern.version").lines().next().unwrap_or("").to_string()));
        v.push(format!("Machine : {}", std::env::consts::ARCH));
      }
    if v.is_empty()
      {
        v.push(format!("OS      : {} {}", std::env::consts::OS, std::env::consts::ARCH));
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
            let modele = cpu
              .lines()
              .find_map(|l| l.strip_prefix("model name").and_then(|s| s.split(':').nth(1)).map(|s| s.trim().to_string()))
              .unwrap_or_default();
            let nb = cpu.matches("processor\t").count().max(cpu.matches("processor:").count());
            let mhz = cpu
              .lines()
              .find_map(|l| l.strip_prefix("cpu MHz").and_then(|s| s.split(':').nth(1)).and_then(|s| s.trim().parse::<f64>().ok()))
              .unwrap_or(0.0);
            let freq = if mhz > 0.0 { format!(" @ {:.1} GHz", mhz / 1000.0) } else { String::new() };
            v.push(format!("CPU     : {modele} ({nb} cœurs{freq})"));
          }
        if let Ok(mem) = std::fs::read_to_string("/proc/meminfo")
          {
            let get = |cle: &str| mem.lines().find_map(|l| l.strip_prefix(cle).and_then(|s| s.split_whitespace().next()?.parse::<u64>().ok())).unwrap_or(0);
            let total = get("MemTotal:");
            let swap = get("SwapTotal:");
            v.push(format!("RAM     : {} (swap {})", crate::top::octets_lisibles(total * 1024), crate::top::octets_lisibles(swap * 1024)));
          }
      }
    #[cfg(target_os = "freebsd")]
      {
        let s = |nom: &str| std::process::Command::new("sysctl").args(["-n", nom]).output().ok()
          .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        v.push(format!("CPU     : {} ({} cœurs)", s("hw.model"), s("hw.ncpu")));
        if let Some(phys) = crate::providers::sysctl_entier_pub("hw.physmem")
          {
            let swap = crate::providers::sysctl_entier_pub("vm.swap_total").unwrap_or(0);
            v.push(format!("RAM     : {} (swap {})", crate::top::octets_lisibles(phys), crate::top::octets_lisibles(swap)));
          }
      }
    if v.is_empty()
      {
        v.push("Détails hardware indisponibles.".to_string());
      }
    v
  }

/// Disques physiques (depuis `/sys/block`, hors loop/ram/zram) avec leur
/// modèle et leurs partitions. FreeBSD : `kern.disks` + taille via `diskinfo`.
fn lignes_disques() -> Vec<String>
  {
    let mut v = Vec::new();
    #[cfg(target_os = "linux")]
      {
        let Ok(rd) = std::fs::read_dir("/sys/block") else
          {
            v.push("  (/sys/block indisponible)".to_string());
            return v;
          };
        let mut disques: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        disques.sort();
        for nom in disques
          {
            if nom.starts_with("loop") || nom.starts_with("ram") || nom.starts_with("zram") || nom.starts_with("dm-")
              {
                continue;
              }
            let base = format!("/sys/block/{nom}");
            let taille = std::fs::read_to_string(format!("{base}/size"))
              .ok()
              .and_then(|s| s.trim().parse::<u64>().ok())
              .unwrap_or(0)
              * 512;
            let modele = std::fs::read_to_string(format!("{base}/device/model"))
              .ok()
              .map(|s| s.trim().to_string())
              .filter(|s| !s.is_empty())
              .or_else(|| {
                let vendor = std::fs::read_to_string(format!("{base}/device/vendor")).ok().map(|s| s.trim().to_string()).unwrap_or_default();
                let model = std::fs::read_to_string(format!("{base}/device/model")).ok().map(|s| s.trim().to_string()).unwrap_or_default();
                let m = format!("{vendor} {model}");
                if m.trim().is_empty() { None } else { Some(m) }
              })
              .unwrap_or_default();
            v.push(format!("  {:<14} {:>10}  {}", nom, crate::top::octets_lisibles(taille), modele));
            // Partitions = sous-répertoires de /sys/block/<disque> dont le nom
            // commence par celui du disque et qui ont un fichier `size`.
            if let Ok(parts) = std::fs::read_dir(&base)
              {
                let mut parts: Vec<String> = parts
                  .flatten()
                  .map(|e| e.file_name().to_string_lossy().to_string())
                  .filter(|pn| pn.starts_with(&nom) && std::fs::read_to_string(format!("/sys/block/{nom}/{pn}/size")).is_ok())
                  .collect();
                parts.sort();
                for pn in parts
                  {
                    let pt = std::fs::read_to_string(format!("/sys/block/{nom}/{pn}/size"))
                      .ok()
                      .and_then(|s| s.trim().parse::<u64>().ok())
                      .unwrap_or(0)
                      * 512;
                    v.push(format!("    {:<12} {:>10}", pn, crate::top::octets_lisibles(pt)));
                  }
              }
          }
        if v.is_empty()
          {
            v.push("  (aucun disque détecté)".to_string());
          }
      }
    #[cfg(target_os = "freebsd")]
      {
        let Ok(sortie) = std::process::Command::new("sysctl").args(["-n", "kern.disks"]).output() else
          {
            v.push("  (kern.disks indisponible)".to_string());
            return v;
          };
        for d in String::from_utf8_lossy(&sortie.stdout).split_whitespace()
          {
            // Taille via diskinfo (3e champ : octets) si disponible.
            let taille = std::process::Command::new("diskinfo").arg(d).output().ok()
              .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                  .lines()
                  .next()
                  .and_then(|l| l.split_whitespace().nth(2))
                  .and_then(|s| s.parse::<u64>().ok())
              })
              .unwrap_or(0);
            v.push(format!("  {:<14} {:>10}", d, crate::top::octets_lisibles(taille)));
          }
        if v.is_empty()
          {
            v.push("  (aucun disque détecté)".to_string());
          }
      }
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
      {
        v.push("  (non supporté sur cet OS)".to_string());
      }
    v
  }

/// Parse la sortie de `df -hT` en colonnes :
/// `[source, fstype, taille, utilisé, dispo, uti%, monté sur]`.
fn parse_df(contenu: &str) -> Vec<Vec<String>>
  {
    let mut v = Vec::new();
    for l in contenu.lines().skip(1)
      {
        let c: Vec<&str> = l.split_whitespace().collect();
        if c.len() >= 7
          {
            v.push(vec![c[0].to_string(), c[1].to_string(), c[2].to_string(), c[3].to_string(), c[4].to_string(), c[5].to_string(), c[6..].join(" ")]);
          }
      }
    v
  }

/// Lignes `df -hT` filtrées (`periph` = source commençant par `/dev/`, sinon
/// montages virtuels), formatées en colonnes alignées.
fn lignes_fs(periph: bool) -> Vec<String>
  {
    let Ok(sortie) = std::process::Command::new("df").args(["-hT"]).output() else
      {
        return vec!["  (df indisponible)".to_string()];
      };
    let toutes = parse_df(&String::from_utf8_lossy(&sortie.stdout));
    let lignes: Vec<Vec<String>> = toutes.into_iter().filter(|c| c[0].starts_with("/dev/") == periph).collect();
    if lignes.is_empty()
      {
        return vec!["  (aucun)".to_string()];
      }
    let entete = ["Périphérique", "Type", "Taille", "Utilisé", "Dispo", "Uti%", "Monté sur"];
    let mut w = [0usize; 7];
    for (i, h) in entete.iter().enumerate()
      {
        w[i] = h.chars().count();
      }
    for c in &lignes
      {
        for i in 0..7
          {
            w[i] = w[i].max(c[i].chars().count());
          }
      }
    let mut v = Vec::new();
    let mut head = String::from("  ");
    for i in 0..6
      {
        head.push_str(&format!("{:<w$} ", entete[i], w = w[i]));
      }
    head.push_str(entete[6]);
    v.push(head);
    for c in &lignes
      {
        let mut l = String::from("  ");
        l.push_str(&format!("{:<w0$} {:<w1$} {:>w2$} {:>w3$} {:>w4$} {:>w5$}  {}", c[0], c[1], c[2], c[3], c[4], c[5], c[6], w0 = w[0], w1 = w[1], w2 = w[2], w3 = w[3], w4 = w[4], w5 = w[5]));
        v.push(l);
      }
    v
  }

#[cfg(test)]
mod tests
  {
    use super::*;

    #[test]
    fn le_detail_systeme_produit_les_sections()
      {
        let l = lignes_detail_systeme();
        assert!(l.iter().any(|l| l.contains("Système d'exploitation")), "{l:?}");
        assert!(l.iter().any(|l| l.contains("Matériel")), "{l:?}");
        assert!(l.iter().any(|l| l.contains("Disques et partitions")), "{l:?}");
        assert!(l.iter().any(|l| l.contains("Systèmes de fichiers")), "{l:?}");
        assert!(l.iter().any(|l| l.contains("Montages virtuels")), "{l:?}");
      }

    #[test]
    fn le_parse_df_decoupe_les_colonnes()
      {
        let brut = "Sys. de fichiers Type Taille Utilisé Dispo Uti% Monté sur\n/dev/nvme0n1p6 ext4 91G 38G 49G 44% /\ntmpfs tmpfs 1,6G 2,7M 1,6G 1% /run\n";
        let l = parse_df(brut);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0][0], "/dev/nvme0n1p6");
        assert_eq!(l[0][1], "ext4");
        assert_eq!(l[0][6], "/");
        assert_eq!(l[1][6], "/run");
      }

    #[test]
    fn les_fs_separent_peripheriques_et_virtuels()
      {
        let brut = "Sys. de fichiers Type Taille Utilisé Dispo Uti% Monté sur\n/dev/sda1 ext4 91G 38G 49G 44% /\ntmpfs tmpfs 1,6G 2,7M 1,6G 1% /run\n";
        let periph = parse_df(brut).into_iter().filter(|c| c[0].starts_with("/dev/")).count();
        let virt = parse_df(brut).into_iter().filter(|c| !c[0].starts_with("/dev/")).count();
        assert_eq!(periph, 1);
        assert_eq!(virt, 1);
      }
  }
