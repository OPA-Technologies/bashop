//! Horloge robuste pour les vieux kernels (ex. SRM 4.4 armv7) : leur vDSO
//! est bogué et `clock_gettime` via std **panique** (EINVAL) — pour
//! `CLOCK_REALTIME` comme pour `CLOCK_MONOTONIC`. On passe par l'appel système
//! direct (`libc::syscall`), qui lui fonctionne.

use std::time::Duration;

/// `Instant` de remplacement, basé sur `CLOCK_MONOTONIC` lu par appel système
/// direct (Linux) ; hors Linux, adossé à `std::time::Instant`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct InstantSrm(Duration);

impl InstantSrm
  {
    /// Instant courant (monotonic).
    pub fn now() -> Self
      {
        #[cfg(target_os = "linux")]
          {
            let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
            let r = unsafe { libc::syscall(libc::SYS_clock_gettime, libc::CLOCK_MONOTONIC, &mut ts) };
            if r == 0
              {
                return Self(Duration::new(ts.tv_sec.max(0) as u64, ts.tv_nsec.max(0) as u32));
              }
          }
        static REF: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        Self(REF.get_or_init(std::time::Instant::now).elapsed())
      }

    /// Durée écoulée depuis cet instant.
    pub fn elapsed(&self) -> Duration
      {
        Self::now().0.saturating_sub(self.0)
      }

    /// Durée depuis `plus_tôt` (saturée à zéro).
    pub fn saturating_duration_since(&self, plus_tot: Self) -> Duration
      {
        self.0.saturating_sub(plus_tot.0)
      }

    /// Durée depuis `plus_tot` (nulle si `plus_tot` est dans le futur).
    pub fn duration_since(&self, plus_tot: Self) -> Duration
      {
        self.0.checked_sub(plus_tot.0).unwrap_or_default()
      }
  }

impl std::ops::Add<Duration> for InstantSrm
  {
    type Output = Self;
    fn add(self, rhs: Duration) -> Self
      {
        Self(self.0 + rhs)
      }
  }

impl std::ops::Sub<Duration> for InstantSrm
  {
    type Output = Self;
    fn sub(self, rhs: Duration) -> Self
      {
        Self(self.0.saturating_sub(rhs))
      }
  }

#[cfg(test)]
mod tests
  {
    use super::*;

    #[test]
    fn instant_srm_avance_et_elapsed_fonctionne()
      {
        let t0 = InstantSrm::now();
        std::thread::sleep(Duration::from_millis(5));
        assert!(t0.elapsed() >= Duration::from_millis(4));
        let futur = t0 + Duration::from_secs(60);
        assert!(futur > t0);
        assert!(t0 >= t0 - Duration::from_secs(1));
      }
  }
