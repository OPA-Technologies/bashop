//! Fournisseurs d'information des segments (`term_stat`, `term_prompt`,
//! `term_context`).
//!
//! Tout est best-effort : une information indisponible renvoie une chaîne vide
//! plutôt que de faire échouer l'affichage.

#[cfg(unix)]
use std::ffi::CStr;
use std::net::{IpAddr, UdpSocket};
use std::sync::OnceLock;
use crate::temps::InstantSrm as Instant;

/// Nom d'utilisateur courant, résolu une fois.
pub fn utilisateur() -> String
  {
    static CACHE: OnceLock<String> = OnceLock::new();
    CACHE
      .get_or_init(|| {
        std::env::var("USER")
          .or_else(|_| std::env::var("LOGNAME"))
          .or_else(|_| std::env::var("USERNAME"))
          .unwrap_or_else(|_| "?".to_string())
      })
      .clone()
  }

/// Nom d'hôte court, résolu une fois.
pub fn hote() -> String
  {
    static CACHE: OnceLock<String> = OnceLock::new();
    CACHE
      .get_or_init(|| {
        if let Ok(nom) = std::env::var("HOSTNAME")
          && !nom.is_empty()
          {
            return nom;
          }
        if let Ok(contenu) = std::fs::read_to_string("/proc/sys/kernel/hostname")
          {
            let nom = contenu.trim();
            if !nom.is_empty()
              {
                return nom.to_string();
              }
          }
        if let Ok(contenu) = std::fs::read_to_string("/etc/hostname")
          {
            let nom = contenu.trim();
            if !nom.is_empty()
              {
                return nom.to_string();
              }
          }
        "localhost".to_string()
      })
      .clone()
  }

/// Nom d'hôte pleinement qualifié (FQDN), repli sur le nom court.
///
/// Résolu une seule fois pour la session (`OnceLock`) : les commandes
/// `hostname` et la résolution DNS inverse sont ainsi hors de la boucle de
/// rendu.
pub fn fqdn() -> String
  {
    static CACHE: OnceLock<String> = OnceLock::new();
    CACHE.get_or_init(calculer_fqdn).clone()
  }

/// Calcul du FQDN (hors cache).
fn calculer_fqdn() -> String
  {
    if let Ok(sortie) = std::process::Command::new("hostname").arg("-f").output()
      && sortie.status.success()
      {
        let nom = String::from_utf8_lossy(&sortie.stdout).trim().to_string();
        if !nom.is_empty() && !nom.contains(' ') && !nom.contains('\t') && nom.contains('.')
          {
            return nom;
          }
      }
    if let Ok(sortie) = std::process::Command::new("hostname").arg("-d").output()
      && sortie.status.success()
      {
        let domaine = String::from_utf8_lossy(&sortie.stdout).trim().to_string();
        if domaine_valide(&domaine)
          {
            return format!("{}.{}", hote(), domaine);
          }
      }
    if let Some(domaine) = domaine()
      {
        let hote = hote();
        if hote.contains('.')
          {
            return hote;
          }
        return format!("{hote}.{domaine}");
      }
    if let Some(ip) = adresse_ip()
      && let Some(revers) = fqdn_par_revers(&ip)
      {
        return revers;
      }
    hote()
  }

/// Résolution DNS inverse native (PTR), sans commande externe (`dig` absent).
///
/// Utilise `getnameinfo` (résolveur système) côté Unix : indépendant du système
/// et de la plateforme. Le résultat est mis en cache pour la session.
pub fn fqdn_par_revers(ip: &str) -> Option<String>
  {
    static CACHE: OnceLock<Option<String>> = OnceLock::new();
    CACHE.get_or_init(|| {
      let nom = resolver_ptrs(ip)?;
      let nom = nom.trim().trim_end_matches('.').to_string();
      let adresse_ok = ip.parse::<IpAddr>().is_ok() && nom.as_str() != ip;
      if nom.is_empty() || !nom.contains('.') || !adresse_ok
        {
          None
        }
      else
        {
          Some(nom)
        }
    })
    .clone()
  }

/// Interroge le résolveur local pour l'enregistrement PTR de `ip`.
#[cfg(unix)]
fn resolver_ptrs(ip: &str) -> Option<String>
  {
    let adresse = ip.parse::<IpAddr>().ok()?;
    let (pointeur, longueur): (*const libc::sockaddr, libc::socklen_t) = match adresse
      {
        std::net::IpAddr::V4(v4) => {
          let mut sock: libc::sockaddr_in = unsafe { std::mem::zeroed() };
          sock.sin_family = libc::AF_INET as libc::sa_family_t;
          sock.sin_port = 0;
          sock.sin_addr = libc::in_addr { s_addr: u32::from_ne_bytes(v4.octets()) };
          (
            &sock as *const libc::sockaddr_in as *const libc::sockaddr,
            std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
          )
        }
        std::net::IpAddr::V6(v6) => {
          let mut sock: libc::sockaddr_in6 = unsafe { std::mem::zeroed() };
          sock.sin6_family = libc::AF_INET6 as libc::sa_family_t;
          sock.sin6_port = 0;
          sock.sin6_flowinfo = 0;
          sock.sin6_addr = libc::in6_addr { s6_addr: v6.octets() };
          sock.sin6_scope_id = 0;
          (
            &sock as *const libc::sockaddr_in6 as *const libc::sockaddr,
            std::mem::size_of::<libc::sockaddr_in6>() as libc::socklen_t,
          )
        }
      };
    // Les « size_t » (FreeBSD, DragonFly, OpenBSD) remplacent les « socklen_t »
    // (Linux/Android, mais aussi macOS/iOS et NetBSD) pour la taille des buffers
    // hôte/service de `getnameinfo`.
    #[cfg(any(target_os = "freebsd", target_os = "dragonfly", target_os = "openbsd"))]
    type TailleTampon = libc::size_t;
    #[cfg(not(any(target_os = "freebsd", target_os = "dragonfly", target_os = "openbsd")))]
    type TailleTampon = libc::socklen_t;
    let mut tampon = vec![0u8; libc::NI_MAXHOST as usize];
    let code = unsafe {
      libc::getnameinfo(
        pointeur,
        longueur,
        tampon.as_mut_ptr() as *mut libc::c_char,
        tampon.len() as TailleTampon,
        std::ptr::null_mut(),
        0,
        libc::NI_NAMEREQD,
      )
    };
    if code != 0
      {
        return None;
      }
    CStr::from_bytes_until_nul(&tampon)
      .ok()
      .and_then(|cstr| cstr.to_str().ok().map(|n| n.to_string()))
  }

/// Résolution DNS inverse non disponible hors Unix.
#[cfg(not(unix))]
fn resolver_ptrs(_ip: &str) -> Option<String>
  {
    None
  }

/// Indique si une chaîne est un nom de domaine plausible.
fn domaine_valide(domaine: &str) -> bool
  {
    !domaine.is_empty() && !domaine.contains(' ') && domaine != "(none)" && domaine != "localdomain"
  }

/// Domaine DNS local (`dnsdomainname`, puis `/etc/resolv.conf`), résolu une fois.
fn domaine() -> Option<String>
  {
    static CACHE: OnceLock<Option<String>> = OnceLock::new();
    CACHE.get_or_init(calculer_domaine).clone()
  }

/// Calcul du domaine (hors cache).
fn calculer_domaine() -> Option<String>
  {
    if let Ok(sortie) = std::process::Command::new("dnsdomainname").output()
      && sortie.status.success()
      {
        let domaine = String::from_utf8_lossy(&sortie.stdout).trim().to_string();
        if domaine_valide(&domaine)
          {
            return Some(domaine);
          }
      }
    if let Ok(contenu) = std::fs::read_to_string("/etc/resolv.conf")
      {
        for ligne in contenu.lines()
          {
            let mut mots = ligne.split_whitespace();
            if let Some("domain" | "search") = mots.next()
              && let Some(domaine) = mots.next()
              && domaine_valide(domaine)
              {
                return Some(domaine.to_string());
              }
          }
      }
    None
  }

/// Adresse IP locale (aucun paquet émis : on ne fait que lier puis connecter).
///
/// Résolue une seule fois pour la session.
pub fn adresse_ip() -> Option<String>
  {
    static CACHE: OnceLock<Option<String>> = OnceLock::new();
    CACHE.get_or_init(|| {
      let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
      socket.connect("8.8.8.8:80").ok()?;
      socket.local_addr().ok().map(|adresse| adresse.ip().to_string())
    })
    .clone()
  }

/// Identité : `user@host`.
pub fn identite() -> String
  {
    format!("{}@{}", utilisateur(), hote())
  }

/// Nom du terminal de la session (ex. `/dev/pts/3`), résolu une seule fois.
///
/// Essaie les descripteurs 0, 1 puis 2 via `ttyname_r` ; si aucun n'est un
/// tty, renvoie une chaîne vide.
#[cfg(unix)]
pub fn tty() -> String
  {
    static CACHE: OnceLock<String> = OnceLock::new();
    CACHE
      .get_or_init(|| {
        for fd in [0, 1, 2]
          {
            let mut tampon = [0u8; 256];
            let r = unsafe {
              libc::ttyname_r(fd, tampon.as_mut_ptr().cast::<libc::c_char>(), tampon.len())
            };
            if r == 0
              {
                let nom = unsafe { CStr::from_ptr(tampon.as_ptr().cast::<libc::c_char>()) };
                let nom = nom.to_string_lossy().into_owned();
                if !nom.is_empty()
                  {
                    return nom;
                  }
              }
          }
        String::new()
      })
      .clone()
  }

/// Nom du terminal de la session — hors Unix, toujours vide.
#[cfg(not(unix))]
pub fn tty() -> String
  {
    String::new()
  }

/// Nom d'OS et flavor lisibles, résolu une fois (lecture d'`/etc/os-release`).
pub fn os_flavor() -> String
  {
    static CACHE: OnceLock<String> = OnceLock::new();
    CACHE.get_or_init(|| {
      let os = std::env::consts::OS;
      if os == "linux"
        && let Ok(os_release) = std::fs::read_to_string("/etc/os-release")
        {
          for ligne in os_release.lines()
            {
              if let Some(nom) = ligne.strip_prefix("PRETTY_NAME=")
                {
                  return nom.trim_matches('"').to_string();
                }
            }
        }
      format!("{} ({})", os, std::env::consts::ARCH)
    })
    .clone()
  }

/// Code pays déduit de la locale (`fr_FR` → `FR`), résolu une fois.
pub fn code_pays() -> String
  {
    static CACHE: OnceLock<String> = OnceLock::new();
    CACHE.get_or_init(|| {
      let locale = std::env::var("LANG").or_else(|_| std::env::var("LC_ALL")).unwrap_or_default();
      let locale = locale.split('.').next().unwrap_or("");
      if let Some((_, pays)) = locale.split_once('_')
        {
          let pays = pays.split('@').next().unwrap_or("").to_ascii_uppercase();
          if pays.len() == 2 && pays.chars().all(|c| c.is_ascii_alphabetic())
            {
              return pays;
            }
        }
      "??".to_string()
    })
    .clone()
  }

/// Instant courant en `OffsetDateTime`, **sans passer par le vDSO** : sur les
/// vieux kernels ARM (ex. SRM 4.4), `clock_gettime` via le vDSO échoue
/// (EINVAL) et `SystemTime::now()` panique — y compris dans
/// `time::UtcOffset::current_local_offset()`. On lit l'heure par l'appel
/// système direct, et l'offset local via `localtime_r` (qui prend le time_t en
/// paramètre, aucune horloge impliquée).
fn maintenant_reel() -> time::OffsetDateTime
  {
    #[cfg(all(unix, target_os = "linux"))]
      {
        let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        let r = unsafe { libc::syscall(libc::SYS_clock_gettime, libc::CLOCK_REALTIME, &mut ts) };
        if r == 0 && ts.tv_sec > 0
          {
            if let Ok(utc) = time::OffsetDateTime::from_unix_timestamp(ts.tv_sec as i64)
              {
                // Offset local via localtime_r (tm_gmtoff), sans horloge.
                let t = ts.tv_sec as libc::time_t;
                let mut tm: libc::tm = unsafe { std::mem::zeroed() };
                let off = if unsafe { libc::localtime_r(&t, &mut tm) }.is_null()
                  {
                    0
                  }
                else
                  {
                    tm.tm_gmtoff as i32
                  };
                return utc.to_offset(time::UtcOffset::from_whole_seconds(off).unwrap_or(time::UtcOffset::UTC));
              }
          }
        return time::OffsetDateTime::UNIX_EPOCH;
      }
    #[cfg(not(all(unix, target_os = "linux")))]
      {
        time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc())
      }
  }

/// Date et heure locales (complètes) et UTC (jour mois heure minute).
pub fn horloge() -> (String, String)
  {
    let local_format = time::macros::format_description!("[year]-[month]-[day] [hour]:[minute]:[second]");
    let utc_format = time::macros::format_description!("[day]/[month] [hour]:[minute]");
    let maintenant = maintenant_reel();
    let local = maintenant.format(&local_format).unwrap_or_default();
    let utc = maintenant.to_offset(time::UtcOffset::UTC).format(&utc_format).unwrap_or_default();
    (local, utc)
  }

/// Heure locale au format `HH:MM:SS`.
pub fn heure() -> String
  {
    let format = time::macros::format_description!("[hour]:[minute]:[second]");
    maintenant_reel().format(&format).unwrap_or_default()
  }

/// Drapeau (indicateurs régionaux Unicode) d'un code pays à deux lettres.
pub fn drapeau(code: &str) -> String
  {
    let code = code.trim().to_ascii_uppercase();
    let lettres: Vec<char> = code.chars().collect();
    if lettres.len() != 2 || !lettres.iter().all(char::is_ascii_uppercase)
      {
        return String::new();
      }
    let mut drapeau = String::new();
    for lettre in lettres
      {
        let point = 0x1F1E6u32 + (lettre as u32 - 'A' as u32);
        if let Some(symbole) = char::from_u32(point)
          {
            drapeau.push(symbole);
          }
      }
    drapeau
  }

/// Mesure compacte io / réseau / mémoire / cpu, rafraîchie périodiquement.
///
/// Les débits sont calculés par différence entre deux échantillons successifs.
pub struct MesureSysteme
  {
    precedent: Option<Echantillon>,
    pub texte: String,
  }

struct Echantillon
  {
    cpu_total: u64,
    cpu_inactif: u64,
    io_lus: u64,
    io_ecrits: u64,
    net_entree: u64,
    net_sortie: u64,
    instant: Instant,
  }

impl MesureSysteme
  {
    /// Crée une mesure et effectue un premier échantillonnage.
    pub fn nouveau() -> Self
      {
        let mut mesure = Self { precedent: None, texte: String::new() };
        mesure.maj();
        mesure
      }

    /// Rééchantillonne et met à jour le texte affiché.
    pub fn maj(&mut self)
      {
        let maintenant = Instant::now();
        let (cpu_total, cpu_inactif) = lire_cpu();
        let (io_lus, io_ecrits) = lire_io();
        let (net_entree, net_sortie) = lire_net();
        if let Some(precedent) = &self.precedent
          {
            let delta_total = cpu_total.saturating_sub(precedent.cpu_total);
            let delta_inactif = cpu_inactif.saturating_sub(precedent.cpu_inactif);
            let delta_io_lus = io_lus.saturating_sub(precedent.io_lus);
            let delta_io_ecrits = io_ecrits.saturating_sub(precedent.io_ecrits);
            let delta_net_entree = net_entree.saturating_sub(precedent.net_entree);
            let delta_net_sortie = net_sortie.saturating_sub(precedent.net_sortie);
            let ecoule = maintenant.duration_since(precedent.instant).as_secs_f64();
            // Évite `f64::max`, absent de la libm musl ARMv7 soft-float
            // (`fmaximum_num`), qui casserait l'édition de liens.
            let secondes = if ecoule < 0.001
              {
                0.001
              }
            else
              {
                ecoule
              };
            let cpu = if delta_total > 0
              {
                100.0 * (1.0 - delta_inactif as f64 / delta_total as f64)
              }
            else
              {
                0.0
              };
            let debit_io_lus = delta_io_lus as f64 / secondes;
            let debit_io_ecrits = delta_io_ecrits as f64 / secondes;
            let debit_entree = delta_net_entree as f64 / secondes;
            let debit_sortie = delta_net_sortie as f64 / secondes;
            let memoire = lire_memoire();
            self.texte = formater_mesure(debit_io_lus, debit_io_ecrits, debit_entree, debit_sortie, memoire, cpu);
          }
        self.precedent = Some(Echantillon {
          cpu_total,
          cpu_inactif,
          io_lus,
          io_ecrits,
          net_entree,
          net_sortie,
          instant: maintenant,
        });
      }
  }

fn lire_cpu() -> (u64, u64)
  {
    #[cfg(target_os = "linux")]
      {
        let Ok(contenu) = std::fs::read_to_string("/proc/stat") else
          {
            return (0, 0);
          };
        let Some(ligne) = contenu.lines().next() else
          {
            return (0, 0);
          };
        let champs: Vec<u64> = ligne.split_whitespace().skip(1).filter_map(|v| v.parse().ok()).collect();
        let total: u64 = champs.iter().sum();
        let inactif = champs.get(3).copied().unwrap_or(0) + champs.get(4).copied().unwrap_or(0);
        (total, inactif)
      }
    #[cfg(target_os = "freebsd")]
      {
        // kern.cp_time : [user, nice, system, interrupt, idle] en ticks (u64 ×5)
        let Some(buf) = sysctl_lecture("kern.cp_time") else
          {
            return (0, 0);
          };
        if buf.len() < 5 * 8
          {
            return (0, 0);
          }
        let mut v = [0u64; 5];
        for i in 0..5
          {
            v[i] = u64::from_le_bytes(buf[i * 8..i * 8 + 8].try_into().unwrap_or([0; 8]));
          }
        let total: u64 = v.iter().sum();
        (total, v[4])
      }
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
      {
        (0, 0)
      }
  }

/// Lecture brute d'un sysctl FreeBSD par son nom (équivalent `sysctl -n`).
#[cfg(target_os = "freebsd")]
fn sysctl_lecture(nom: &str) -> Option<Vec<u8>>
  {
    use std::ffi::CString;
    let nom = CString::new(nom).ok()?;
    let mut taille = 0usize;
    let r = unsafe {
      libc::sysctlbyname(nom.as_ptr(), std::ptr::null_mut(), &mut taille, std::ptr::null_mut(), 0)
    };
    if r != 0 || taille == 0
      {
        return None;
      }
    let mut buf = vec![0u8; taille];
    let r = unsafe {
      libc::sysctlbyname(nom.as_ptr(), buf.as_mut_ptr() as *mut libc::c_void, &mut taille, std::ptr::null_mut(), 0)
    };
    if r != 0
      {
        return None;
      }
    buf.truncate(taille);
    Some(buf)
  }

/// Lecture d'un sysctl FreeBSD scalaire : u32 (len 4) ou u64 (len 8),
/// en little-endian (`hw.physmem` est u64, `vm.stats.vm.v_*` et
/// `kern.devstat.numdevs` sont des u_int).
#[cfg(target_os = "freebsd")]
fn sysctl_entier(nom: &str) -> Option<u64>
  {
    let buf = sysctl_lecture(nom)?;
    match buf.len()
      {
        4 => Some(u32::from_le_bytes(buf[..4].try_into().ok()?) as u64),
        8 => Some(u64::from_le_bytes(buf[..8].try_into().ok()?)),
        _ => None,
      }
  }

/// Version publique de [`sysctl_entier`] (pour le module `top`).
#[cfg(target_os = "freebsd")]
pub fn sysctl_entier_pub(nom: &str) -> Option<u64>
  {
    sysctl_entier(nom)
  }

fn lire_memoire() -> u64
  {
    #[cfg(target_os = "linux")]
      {
        let Ok(contenu) = std::fs::read_to_string("/proc/meminfo") else
          {
            return 0;
          };
        let mut total = 0u64;
        let mut disponible = 0u64;
        for ligne in contenu.lines()
          {
            if let Some(valeur) = ligne.strip_prefix("MemTotal:")
              {
                total = valeur.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
              }
            else if let Some(valeur) = ligne.strip_prefix("MemAvailable:")
              {
                disponible = valeur.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
              }
          }
        total.saturating_sub(disponible)
          .saturating_mul(100)
          .checked_div(total)
          .map_or(0, |pourcentage| pourcentage.min(100))
      }
    #[cfg(target_os = "freebsd")]
      {
        // hw.physmem (octets) ; pages libres/inactives/cache × v_page_size.
        let Some(physmem) = sysctl_entier("hw.physmem") else
          {
            return 0;
          };
        let page_size = sysctl_entier("vm.stats.vm.v_page_size").unwrap_or(4096);
        let free = sysctl_entier("vm.stats.vm.v_free_count").unwrap_or(0);
        let inactive = sysctl_entier("vm.stats.vm.v_inactive_count").unwrap_or(0);
        let cache = sysctl_entier("vm.stats.vm.v_cache_count").unwrap_or(0);
        pourcentage_memoire(physmem, page_size, free, inactive, cache)
      }
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
      {
        0
      }
  }

/// Pourcentage de mémoire utilisée : `libre ≈ (free + inactive + cache) ×
/// page_size`, `utilisée = physmem − libre` (borné à [0, 100]).
#[cfg(any(target_os = "freebsd", test))]
fn pourcentage_memoire(physmem: u64, page_size: u64, free: u64, inactive: u64, cache: u64) -> u64
  {
    if physmem == 0
      {
        return 0;
      }
    let libre = free.saturating_add(inactive).saturating_add(cache).saturating_mul(page_size);
    let utilise = physmem.saturating_sub(libre.min(physmem));
    utilise.saturating_mul(100).checked_div(physmem).map_or(0, |p| p.min(100))
  }

fn lire_io() -> (u64, u64)
  {
    #[cfg(target_os = "linux")]
      {
        let Ok(contenu) = std::fs::read_to_string("/proc/diskstats") else
          {
            return (0, 0);
          };
        let mut lus = 0u64;
        let mut ecrits = 0u64;
        for ligne in contenu.lines()
          {
            let champs: Vec<&str> = ligne.split_whitespace().collect();
            if champs.len() < 10
              {
                continue;
              }
            lus = lus.saturating_add(champs[5].parse::<u64>().unwrap_or(0).saturating_mul(512));
            ecrits = ecrits.saturating_add(champs[9].parse::<u64>().unwrap_or(0).saturating_mul(512));
          }
        (lus, ecrits)
      }
    #[cfg(target_os = "freebsd")]
      {
        // kern.devstat.all : tableau binaire de struct devstat. Offset de
        // bytes[] = 72 (aligné 8), DEVSTAT_READ=1, DEVSTAT_WRITE=2.
        let Some(buf) = sysctl_lecture("kern.devstat.all") else
          {
            return (0, 0);
          };
        let Some(n) = sysctl_entier("kern.devstat.numdevs") else
          {
            return (0, 0);
          };
        let n = n as usize;
        if n == 0 || buf.is_empty() || buf.len() < n * 8
          {
            return (0, 0);
          }
        // sizeof(struct devstat) = 288 sur FreeBSD 13/14/15 ; on le retrouve
        // robusttement en alignant le quotient len/numdevs vers le bas sur 8.
        let stride = (buf.len() / n / 8) * 8;
        if stride < 72 + 24
          {
            return (0, 0);
          }
        let mut lus = 0u64;
        let mut ecrits = 0u64;
        for i in 0..n
          {
            let base = i * stride + 72;
            lus = lus.saturating_add(u64::from_le_bytes(buf[base + 8..base + 16].try_into().unwrap_or([0; 8])));
            ecrits = ecrits.saturating_add(u64::from_le_bytes(buf[base + 16..base + 24].try_into().unwrap_or([0; 8])));
          }
        (lus, ecrits)
      }
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
      {
        (0, 0)
      }
  }

/// Lit `/proc/net/dev` et renvoie le total (octets reçus, octets émis).
fn lire_net() -> (u64, u64)
  {
    #[cfg(target_os = "linux")]
      {
        let Ok(contenu) = std::fs::read_to_string("/proc/net/dev") else
          {
            return (0, 0);
          };
        parse_reseau(&contenu)
      }
    #[cfg(target_os = "freebsd")]
      {
        // netstat -ibn : compteurs d'octets par interface. Un fork à chaque
        // tick (0,5 s) reste acceptable.
        let Ok(sortie) = std::process::Command::new("netstat").args(["-ibn"]).output() else
          {
            return (0, 0);
          };
        parse_netstat_ib(&String::from_utf8_lossy(&sortie.stdout))
      }
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
      {
        (0, 0)
      }
  }

/// Parse la sortie de `netstat -ibn` (FreeBSD) : renvoie (octets reçus, octets
/// émis). Seules les lignes `<Link#N>` sont sommées (compteurs hardware par
/// interface) pour éviter le double comptage IPv4/IPv6 ; `lo*` est ignoré.
#[cfg(any(target_os = "freebsd", test))]
fn parse_netstat_ib(contenu: &str) -> (u64, u64)
  {
    let mut recus = 0u64;
    let mut emis = 0u64;
    let mut ibytes = None;
    let mut obytes = None;
    for ligne in contenu.lines()
      {
        let champs: Vec<&str> = ligne.split_whitespace().collect();
        if champs.first() == Some(&"Name")
          {
            for (i, c) in champs.iter().enumerate()
              {
                if *c == "Ibytes"
                  {
                    ibytes = Some(i);
                  }
                if *c == "Obytes"
                  {
                    obytes = Some(i);
                  }
              }
            continue;
          }
        let (Some(ib), Some(ob)) = (ibytes, obytes) else
          {
            continue;
          };
        if champs.len() <= ob
          {
            continue;
          }
        let nom = champs[0];
        let reseau = champs.get(2).copied().unwrap_or("");
        if nom.starts_with("lo") || !reseau.contains("<Link#")
          {
            continue;
          }
        recus = recus.saturating_add(champs[ib].parse::<u64>().unwrap_or(0));
        emis = emis.saturating_add(champs[ob].parse::<u64>().unwrap_or(0));
      }
    (recus, emis)
  }

/// Version par interface de [`parse_netstat_ib`] (lignes `<Link#N>` uniquement,
/// `lo*` exclu) : (nom, octets reçus, octets émis). Pop-up réseau `term_context`.
#[cfg(any(target_os = "freebsd", test))]
pub fn parse_netstat_ib_par_interface(contenu: &str) -> Vec<(String, u64, u64)>
  {
    let mut sortie = Vec::new();
    let mut ibytes = None;
    let mut obytes = None;
    for ligne in contenu.lines()
      {
        let champs: Vec<&str> = ligne.split_whitespace().collect();
        if champs.first() == Some(&"Name")
          {
            for (i, c) in champs.iter().enumerate()
              {
                if *c == "Ibytes" { ibytes = Some(i); }
                if *c == "Obytes" { obytes = Some(i); }
              }
            continue;
          }
        let (Some(ib), Some(ob)) = (ibytes, obytes) else { continue };
        if champs.len() <= ob { continue; }
        let nom = champs[0];
        let reseau = champs.get(2).copied().unwrap_or("");
        if nom.starts_with("lo") || !reseau.contains("<Link#") { continue; }
        sortie.push((
          nom.to_string(),
          champs[ib].parse::<u64>().unwrap_or(0),
          champs[ob].parse::<u64>().unwrap_or(0),
        ));
      }
    sortie
  }

/// Somme les octets reçus/émis de `/proc/net/dev`, en **ignorant `lo`** (le
/// trafic loopback ne doit pas gonfler le débit affiché).
#[cfg(any(target_os = "linux", test))]
fn parse_reseau(contenu: &str) -> (u64, u64)
  {
    let mut recus = 0u64;
    let mut emis = 0u64;
    for ligne in contenu.lines()
      {
        let Some((interface, reste)) = ligne.split_once(':') else
          {
            continue;
          };
        if interface.trim() == "lo"
          {
            continue;
          }
        let champs: Vec<&str> = reste.split_whitespace().collect();
        if champs.len() < 9
          {
            continue;
          }
        let octets_recus = champs[0].parse::<u64>().unwrap_or(0);
        let octets_emis = champs[8].parse::<u64>().unwrap_or(0);
        recus = recus.saturating_add(octets_recus);
        emis = emis.saturating_add(octets_emis);
      }
    (recus, emis)
  }

/// Version par interface de [`parse_reseau`] : (nom, octets reçus, octets émis),
/// `lo` exclu. Utilisée par le top réseau de la pop-up `term_context`.
#[cfg(any(target_os = "linux", test))]
pub fn parse_reseau_par_interface(contenu: &str) -> Vec<(String, u64, u64)>
  {
    let mut sortie = Vec::new();
    for ligne in contenu.lines()
      {
        let Some((interface, reste)) = ligne.split_once(':') else
          {
            continue;
          };
        let nom = interface.trim().to_string();
        if nom == "lo"
          {
            continue;
          }
        let champs: Vec<&str> = reste.split_whitespace().collect();
        if champs.len() < 9
          {
            continue;
          }
        let recus = champs[0].parse::<u64>().unwrap_or(0);
        let emis = champs[8].parse::<u64>().unwrap_or(0);
        sortie.push((nom, recus, emis));
      }
    sortie
  }

/// Formate un débit en bits/s (version publique pour le module `top`).
pub fn debit_bits_lisible_pub(octets_par_seconde: f64) -> String
  {
    debit_bits_lisible(octets_par_seconde)
  }

/// Formate un débit en **bits/s** (convention SI : 1 Kbit/s = 1000 bit/s) :
/// valeur toujours au format `xyz.0` sur 5 caractères (`{:>5.1}`) + unité
/// sur 6 caractères fixes (`bit/s `, `Kbit/s`, `Mbit/s`, `Gbit/s`) → **12
/// caractères quoi qu'il arrive**, aucun yoyo quand l'unité change.
/// Affiché pour Net ↓/↑ et IO dans `term_context` (compteurs en octets, × 8).
fn debit_bits_lisible(octets_par_seconde: f64) -> String
  {
    let unites = ["bit/s ", "Kbit/s", "Mbit/s", "Gbit/s"];
    let mut valeur = octets_par_seconde * 8.0;
    let mut rang = 0;
    while valeur >= 1000.0 && rang < unites.len() - 1
      {
        valeur /= 1000.0;
        rang += 1;
      }
    // Plafond 999.9 au rang max : la valeur tient toujours dans 5 caractères.
    if rang == unites.len() - 1 && valeur > 999.9
      {
        // Évite `f64::min` (`fminimum_num`), absent de la libm musl ARMv7
        // soft-float — même piège que `f64::max` dans `maj()`.
        valeur = 999.9;
      }
    format!("{:>5.1} {}", valeur, unites[rang])
  }

/// Formate les compteurs système en **colonnes de largeur fixe** (alignées à
/// droite) : la zone droite de `term_context` garde toujours la même largeur,
/// aucun yoyo quand les valeurs changent. Chaque débit fait exactement 12
/// caractères (valeur `xyz.0` sur 5 + unité sur 6).
fn formater_mesure(io_lus: f64, io_ecrits: f64, net_entree: f64, net_sortie: f64, memoire: u64, cpu: f64) -> String
  {
    format!(
      "Net ↓{:>12} ↑{:>12}  IO ↓{:>12} ↑{:>12}  MEM {:>3}%  CPU {:>3.0}%",
      debit_bits_lisible(net_entree),
      debit_bits_lisible(net_sortie),
      debit_bits_lisible(io_lus),
      debit_bits_lisible(io_ecrits),
      memoire,
      cpu
    )
  }

/// Masque les données sensibles d'une chaîne (mode capture).
///
/// Masque les adresses IPv4, les adresses MAC, les affectations de secrets,
/// ainsi que le nom d'hôte court et le FQDN (remplacés par des `#` à longueur
/// constante pour ne pas décaler la mise en page).
pub fn masquer(texte: &str) -> String
  {
    let masque_ip = masquer_ipv4(texte);
    let masque_mac = masquer_mac(&masque_ip);
    let masque_secrets = masquer_secrets(&masque_mac);
    masquer_host(&masque_secrets)
  }

fn masquer_ipv4(texte: &str) -> String
  {
    let caracteres: Vec<char> = texte.chars().collect();
    let mut sortie = String::with_capacity(texte.len());
    let mut i = 0;
    while i < caracteres.len()
      {
        if let Some(longueur) = essayer_ipv4(&caracteres[i..])
          {
            sortie.push_str("x.x.x.x");
            i += longueur;
          }
        else
          {
            sortie.push(caracteres[i]);
            i += 1;
          }
      }
    sortie
  }

fn essayer_ipv4(caracteres: &[char]) -> Option<usize>
  {
    let mut i = 0;
    for groupe in 0..4
      {
        let debut = i;
        let mut valeur = 0u32;
        while i < caracteres.len() && caracteres[i].is_ascii_digit() && i - debut < 3
          {
            valeur = valeur * 10 + caracteres[i].to_digit(10).unwrap();
            i += 1;
          }
        if i == debut || valeur > 255
          {
            return None;
          }
        if groupe < 3
          {
            if caracteres.get(i) != Some(&'.')
              {
                return None;
              }
            i += 1;
          }
      }
    if matches!(caracteres.get(i), Some(c) if c.is_ascii_digit() || *c == '.')
      {
        return None;
      }
    Some(i)
  }

fn masquer_mac(texte: &str) -> String
  {
    let caracteres: Vec<char> = texte.chars().collect();
    let mut sortie = String::with_capacity(texte.len());
    let mut i = 0;
    while i < caracteres.len()
      {
        if let Some(longueur) = essayer_mac(&caracteres[i..])
          {
            sortie.push_str("xx:xx:xx:xx:xx:xx");
            i += longueur;
          }
        else
          {
            sortie.push(caracteres[i]);
            i += 1;
          }
      }
    sortie
  }

fn essayer_mac(caracteres: &[char]) -> Option<usize>
  {
    let mut i = 0;
    for groupe in 0..6
      {
        let debut = i;
        while i < caracteres.len() && i - debut < 2 && caracteres[i].is_ascii_hexdigit()
          {
            i += 1;
          }
        if i - debut != 2
          {
            return None;
          }
        if groupe < 5
          {
            if caracteres.get(i) != Some(&':')
              {
                return None;
              }
            i += 1;
          }
      }
    Some(i)
  }

fn masquer_secrets(texte: &str) -> String
  {
    let minuscule = texte.to_ascii_lowercase();
    for mot in ["password=", "--password", "passwd=", "token=", "api_key=", "secret="]
      {
        if minuscule.contains(mot)
          {
            return "[secret masqué]".to_string();
          }
      }
    texte.to_string()
  }

/// Remplace les occurrences isolées du nom d'hôte court et du FQDN par des
/// `#` de même longueur (les séparateurs `.`/`-` sont conservés).
fn masquer_host(texte: &str) -> String
  {
    let fqdn = fqdn();
    let hote = hote();
    let mut portee: Vec<(usize, usize)> = Vec::new();
    for nom in [fqdn.as_str(), hote.as_str()]
      {
        if nom.is_empty()
          {
            continue;
          }
        let mut position = 0;
        while let Some(relatif) = texte[position..].find(nom)
          {
            let debut = position + relatif;
            let fin = debut + nom.len();
            let avant_ok = debut == 0
              || !texte[..debut].chars().next_back().is_some_and(borne_identifiant);
            let apres_ok = fin == texte.len()
              || !texte[fin..].chars().next().is_some_and(borne_identifiant);
            if avant_ok
              && apres_ok
              && !portee.iter().any(|(o, f)| debut < *f && *o < fin)
              {
                portee.push((debut, fin));
              }
            position = fin;
          }
      }
    portee.sort_unstable();
    let mut sortie = String::with_capacity(texte.len());
    let mut courant = 0;
    for (debut, fin) in portee
      {
        if fin <= courant
          {
            continue;
          }
        sortie.push_str(&texte[courant..debut]);
        for c in texte[debut..fin].chars()
          {
            if c.is_ascii_alphanumeric()
              {
                sortie.push('#');
              }
            else
              {
                sortie.push(c);
              }
          }
        courant = fin;
      }
    sortie.push_str(&texte[courant..]);
    sortie
  }

/// Borne de mot : un caractère qui empêche un masquage au milieu d'un identifiant.
fn borne_identifiant(c: char) -> bool
  {
    c.is_alphanumeric() || c == '_'
  }

#[cfg(test)]
mod tests
  {
    use super::*;

    #[test]
    fn une_ip_est_masquee()
      {
        assert_eq!(masquer("ping 192.168.1.20 ok"), "ping x.x.x.x ok");
      }

    #[test]
    fn un_secret_est_masque()
      {
        assert_eq!(masquer("curl --password=abc"), "[secret masqué]");
      }

    #[test]
    fn le_texte_ordinaire_est_intact()
      {
        assert_eq!(masquer("ls -la /tmp"), "ls -la /tmp");
      }

    #[test]
    fn le_nom_d_hote_est_masque_sans_perte_de_longueur()
      {
        let nom = hote();
        let texte = format!("connexion à {nom} terminée");
        let masque = masquer(&texte);
        assert!(!masque.contains(&nom), "hostname non masqué : {masque}");
        assert_eq!(masque.len(), texte.len(), "longueur modifiée : {masque}");
        assert!(masque.contains('#'), "aucun remplacement : {masque}");
      }

    #[test]
    fn le_fqdn_est_masque_entierement()
      {
        let fqdn = fqdn();
        let texte = format!("serveur={fqdn}");
        let masque = masquer(&texte);
        assert!(!masque.contains(&fqdn), "fqdn non masqué : {masque}");
        assert!(masque.starts_with("serveur="));
      }

    #[test]
    fn le_nom_d_hote_en_milieu_de_mot_n_est_pas_touche()
      {
        let nom = hote();
        let texte = format!("xx{nom}yy");
        assert_eq!(masquer(&texte), texte);
      }

    #[test]
    fn l_heure_locale_a_le_format_attendu()
      {
        let h = heure();
        assert_eq!(h.chars().count(), 8, "format HH:MM:SS attendu : {h}");
      }

    #[test]
    fn un_drapeau_est_construit_depuis_le_code_pays()
      {
        assert_eq!(drapeau("fr"), "\u{1F1EB}\u{1F1F7}");
        assert_eq!(drapeau("??"), "");
      }

    #[test]
    fn les_debits_sont_lisibles_en_bits_sur_12_caracteres_fixes()
      {
        // Format xyz.0 sur 5 caractères + unité sur 6 = 12 caractères fixes,
        // quelle que soit l'unité (bit/s, Kbit/s, Mbit/s, Gbit/s).
        assert_eq!(debit_bits_lisible(0.0), "  0.0 bit/s ");
        assert_eq!(debit_bits_lisible(512.0), "  4.1 Kbit/s"); // 512 o/s * 8 = 4096 bit/s
        assert_eq!(debit_bits_lisible(1536.0), " 12.3 Kbit/s"); // 12288 bit/s
        assert_eq!(debit_bits_lisible(125_000.0), "  1.0 Mbit/s"); // 1 000 000 bit/s
        assert_eq!(debit_bits_lisible(1024.0_f64.powi(3) * 1023.9), "999.9 Gbit/s");
        for v in [0.0, 1.0, 512.0, 1536.0, 125_000.0, 1024.0_f64.powi(3) * 1023.9]
          {
            let s = debit_bits_lisible(v);
            assert_eq!(s.chars().count(), 12, "débit {v} -> {s:?} doit faire 12 caractères");
          }
      }

    #[test]
    fn les_compteurs_systeme_ont_une_largeur_fixe()
      {
        // Quelles que soient les valeurs (extrêmes compris), la chaîne
        // affichée doit toujours faire la même largeur : aucun yoyo.
        let min = formater_mesure(0.0, 0.0, 0.0, 0.0, 0, 0.0);
        let max = formater_mesure(1024.0_f64.powi(3) * 1023.9, 1024.0_f64.powi(3) * 1023.9, 1024.0_f64.powi(3) * 1023.9, 1024.0_f64.powi(3) * 1023.9, 100, 100.0);
        let milieu = formater_mesure(1536.0, 2048.0, 512.0, 1024.0, 42, 7.3);
        assert_eq!(min.chars().count(), max.chars().count(), "{min:?} vs {max:?}");
        assert_eq!(min.chars().count(), milieu.chars().count(), "{min:?} vs {milieu:?}");
      }

    #[test]
    fn parse_reseau_somme_les_interfaces_en_ignorant_lo()
      {
        let contenu = "\
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 1000       10    0    0    0     0          0         0     1000      10    0    0    0     0       0          0
  eth0: 5000       20    0    0    0     0          0         0     2500      15    0    0    0     0       0          0
 wlan0: 3000       30    0    0    0     0          0         0     1500      25    0    0    0     0       0          0
";
        assert_eq!(parse_reseau(contenu), (8000, 4000));
      }

    #[test]
    fn parse_reseau_replie_sur_zero_si_aucune_interface()
      {
        assert_eq!(parse_reseau(""), (0, 0));
        assert_eq!(parse_reseau("face |bytes\n  eth0: 1 2 3\n"), (0, 0));
      }

    #[test]
    fn parse_netstat_ib_somme_les_liens_hardware_sans_lo_et_sans_double_compter()
      {
        // Fixture réelle (watchdog) : re1 apparaît 3 fois (Link, IPv4, IPv6).
        let contenu = "\
Name      Mtu Network         Address                          Ipkts Ierrs Idrop      Ibytes    Opkts Oerrs      Obytes  Coll
lo0     16384 <Link#1>                                  12345     0     0       99999    12345     0       99999     0
re0      1500 <Link#2>        6c:4c:bc:2d:78:77                    0     0     0           0        0     0           0     0
re1      1500 <Link#3>        54:bf:64:67:b7:48               725919     0     0   993868430   448707     0  1701052539     0
re1         - 192.168.2.0/24  192.168.2.96                    725343     -     -   983674509  1498807     -  1694765677     -
re1         - fe80::%re1/64   fe80::56bf:64ff:fe67:b748%re1        0     -     -           0        5     -         320     -
";
        // Seule la ligne <Link#3> de re1 compte : 993868430 reçus, 1701052539 émis.
        assert_eq!(parse_netstat_ib(contenu), (993868430, 1701052539));
        assert_eq!(parse_netstat_ib(""), (0, 0));
        assert_eq!(parse_netstat_ib("Name Mtu Network Address Ipkts Ierrs Idrop Ibytes Opkts Oerrs Obytes Coll\n"), (0, 0));
      }

    #[test]
    fn le_pourcentage_memoire_freebsd_est_calcule_sur_les_pages_libres()
      {
        // 16 Go physique, page 4096, free+inactive+cache = 3588115 pages.
        let physmem = 17_009_401_856u64;
        let libre_pages = 3_576_764u64 + 11_351 + 0;
        let p = pourcentage_memoire(physmem, 4096, 3_576_764, 11_351, 0);
        let attendu = (physmem - libre_pages * 4096) * 100 / physmem;
        assert_eq!(p, attendu);
        assert!(p > 0 && p < 100, "pourcentage attendu dans ]0,100[ : {p}");
        assert_eq!(pourcentage_memoire(0, 4096, 0, 0, 0), 0);
        assert_eq!(pourcentage_memoire(1000, 4096, 1000, 0, 0), 0, "tout libre => 0%");
        assert_eq!(pourcentage_memoire(1000, 4096, 0, 0, 0), 100, "rien de libre => 100%");
      }
  }
