//! Boucle d'entrée sans `std::time::Instant` : sur les vieux kernels (SRM
//! 4.4, vDSO bogué), `crossterm::event::poll/read` panquent (`Instant::now`).
//! On fait donc `poll(2)` directement sur stdin et on décode nous-mêmes les
//! séquences clavier/souris/paste (sous-ensemble de ce que Bashop utilise).

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use std::io::Read;
use std::time::Duration;

/// Attend qu'un événement soit disponible sur stdin, au plus `d`.
/// Via `poll(2)` — aucune horloge, donc aucun vDSO.
pub fn attendre(d: Duration) -> std::io::Result<bool>
  {
    let mut fds = [libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 }];
    let ms = d.as_millis().min(libc::c_int::MAX as u128) as libc::c_int;
    let r = unsafe { libc::poll(fds.as_mut_ptr(), 1, ms) };
    if r < 0
      {
        return Err(std::io::Error::last_os_error());
      }
    Ok(r > 0)
  }

/// Lit les octets disponibles sur stdin (après `attendre` = true).
pub fn lire_disponible() -> std::io::Result<Vec<u8>>
  {
    let mut buf = [0u8; 4096];
    let mut sortie = Vec::new();
    loop
      {
        let mut fds = [libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 }];
        let r = unsafe { libc::poll(fds.as_mut_ptr(), 1, 0) };
        if r <= 0
          {
            break;
          }
        match std::io::stdin().lock().read(&mut buf)
          {
            Ok(0) => break,
            Ok(n) => sortie.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(e) => return Err(e),
          }
      }
    Ok(sortie)
  }

/// Décode des octets d'entrée en événements. Renvoie les événements et le
/// nombre d'octets consommés (le reste, séquence éventuellement tronquée, est
/// à conserver pour la prochaine lecture). Avec `force`, un ESC non suivi est
/// traité comme la touche Échap.
pub fn decoder(octets: &[u8], force: bool) -> (Vec<Event>, usize)
  {
    let mut sortie = Vec::new();
    let mut i = 0usize;
    while i < octets.len()
      {
        let b = octets[i];
        if b == 0x1b
          {
            if i + 1 >= octets.len()
              {
                if force
                  {
                    sortie.push(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
                    i += 1;
                    continue;
                  }
                break;
              }
            match decoder_echappement(&octets[i..])
              {
                Some((ev, taille)) =>
                  {
                    sortie.push(ev);
                    i += taille;
                  }
                None =>
                  {
                    if force
                      {
                        sortie.push(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
                        i += 1;
                      }
                    else
                      {
                        break;
                      }
                  }
              }
            continue;
          }
        // Caractère de contrôle ou imprimable.
        let (code, mods, avance) = match b
          {
            0x0d | 0x0a => (KeyCode::Enter, KeyModifiers::NONE, 1),
            0x09 => (KeyCode::Tab, KeyModifiers::NONE, 1),
            0x7f => (KeyCode::Backspace, KeyModifiers::NONE, 1),
            c if c < 0x20 => (KeyCode::Char((b'a' + c - 1) as char), KeyModifiers::CONTROL, 1),
            _ =>
              {
                let taille = utf8_taille(b).min(octets.len() - i);
                match std::str::from_utf8(&octets[i..i + taille])
                  {
                    Ok(s) => (KeyCode::Char(s.chars().next().unwrap_or(' ')), KeyModifiers::NONE, taille),
                    Err(_) => (KeyCode::Char('?'), KeyModifiers::NONE, 1),
                  }
              }
          };
        sortie.push(Event::Key(KeyEvent::new_with_kind(code, mods, KeyEventKind::Press)));
        i += avance;
      }
    (sortie, i)
  }

fn utf8_taille(b: u8) -> usize
  {
    if b < 0x80 { 1 } else if b >> 5 == 0b110 { 2 } else if b >> 4 == 0b1110 { 3 } else { 4 }
  }

/// Décode une séquence commençant par ESC. Renvoie (événement, taille consommée).
fn decoder_echappement(seq: &[u8]) -> Option<(Event, usize)>
  {
    if seq.len() < 2
      {
        return None;
      }
    match seq[1]
      {
        b'[' => decoder_csi(&seq[2..]).map(|(ev, t)| (ev, t + 2)),
        b'O' =>
          {
            // SS3 : flèches, Home/End, F1-F4.
            if seq.len() < 3
              {
                return None;
              }
            let code = match seq[2]
              {
                b'A' => KeyCode::Up,
                b'B' => KeyCode::Down,
                b'C' => KeyCode::Right,
                b'D' => KeyCode::Left,
                b'H' => KeyCode::Home,
                b'F' => KeyCode::End,
                b'P' => KeyCode::F(1),
                b'Q' => KeyCode::F(2),
                b'R' => KeyCode::F(3),
                b'S' => KeyCode::F(4),
                _ => return None,
              };
            Some((Event::Key(KeyEvent::new_with_kind(code, KeyModifiers::NONE, KeyEventKind::Press)), 3))
          }
        b'\x1b' => None, // double ESC : géré par l'appelant
        c =>
          {
            // Alt+car : ESC puis caractère.
            let code = if c < 0x20
              {
                KeyCode::Char((b'a' + c - 1) as char)
              }
            else
              {
                let taille = utf8_taille(c).min(seq.len() - 1);
                match std::str::from_utf8(&seq[1..1 + taille])
                  {
                    Ok(s) => KeyCode::Char(s.chars().next().unwrap_or('?')),
                    Err(_) => KeyCode::Char('?'),
                  }
              };
            Some((Event::Key(KeyEvent::new_with_kind(code, KeyModifiers::ALT, KeyEventKind::Press)), 1 + 1))
          }
      }
  }

/// Décode une séquence CSI (après `ESC [`). `seq` commence après le `[`.
fn decoder_csi(seq: &[u8]) -> Option<(Event, usize)>
  {
    // Bracketed paste : 200~ ... 201~
    if seq.starts_with(b"200~")
      {
        // Cherche la fin ESC [ 201 ~ ; le contenu est entre les deux.
        if let Some(fin) = trouver_sous_sequence(seq, b"\x1b[201~")
          {
            let contenu = &seq[4..fin];
            let texte = String::from_utf8_lossy(contenu).to_string();
            return Some((Event::Paste(texte), fin + 5));
          }
        return None; // on attend la suite
      }
    // Souris SGR : < b ; x ; y M/m
    if seq.first() == Some(&b'<')
      {
        return decoder_souris_sgr(seq);
      }
    // Paramètres numériques jusqu'à la lettre finale.
    let mut i = 0usize;
    while i < seq.len() && (seq[i].is_ascii_digit() || seq[i] == b';')
      {
        i += 1;
      }
    if i >= seq.len()
      {
        return None; // séquence tronquée, attendre la suite
      }
    let finale = seq[i];
    let params: Vec<u32> = std::str::from_utf8(&seq[..i])
      .ok()?
      .split(';')
      .map(|p| p.parse().unwrap_or(0))
      .collect();
    let taille = i + 1;
    let mut mods = KeyModifiers::NONE;
    if params.len() >= 2 && params[1] > 1
      {
        let m = params[1];
        if m & 1 != 0 { mods |= KeyModifiers::SHIFT; }
        if m & 2 != 0 { mods |= KeyModifiers::ALT; }
        if m & 4 != 0 { mods |= KeyModifiers::CONTROL; }
      }
    let code = match finale
      {
        b'A' => KeyCode::Up,
        b'B' => KeyCode::Down,
        b'C' => KeyCode::Right,
        b'D' => KeyCode::Left,
        b'H' => KeyCode::Home,
        b'F' => KeyCode::End,
        b'Z' => return Some((Event::Key(KeyEvent::new_with_kind(KeyCode::BackTab, KeyModifiers::SHIFT, KeyEventKind::Press)), taille)),
        b'~' => match params.first().copied().unwrap_or(0)
          {
            1 | 7 => KeyCode::Home,
            2 => KeyCode::Insert,
            3 => KeyCode::Delete,
            4 | 8 => KeyCode::End,
            5 => KeyCode::PageUp,
            6 => KeyCode::PageDown,
            11 => KeyCode::F(1),
            12 => KeyCode::F(2),
            13 => KeyCode::F(3),
            14 => KeyCode::F(4),
            15 => KeyCode::F(5),
            17 => KeyCode::F(6),
            18 => KeyCode::F(7),
            19 => KeyCode::F(8),
            20 => KeyCode::F(9),
            21 => KeyCode::F(10),
            23 => KeyCode::F(11),
            24 => KeyCode::F(12),
            _ => return None,
          },
        b'u' =>
          {
            // Protocole Kitty : CSI code ; mods u
            let c = params.first().copied().unwrap_or(0);
            let code = match c
              {
                13 => KeyCode::Enter,
                9 => KeyCode::Tab,
                127 => KeyCode::Backspace,
                57399..=57414 => KeyCode::F((c - 57399 + 1) as u8),
                1..=26 => KeyCode::Char((b'a' + (c - 1) as u8) as char),
                _ => KeyCode::Null,
              };
            KeyCode::Char('\0') /* placeholder */;
            let _ = code;
            return Some((Event::Key(KeyEvent::new_with_kind(code, mods, KeyEventKind::Press)), taille));
          }
        _ => return None,
      };
    Some((Event::Key(KeyEvent::new_with_kind(code, mods, KeyEventKind::Press)), taille))
  }

fn trouver_sous_sequence(seq: &[u8], motif: &[u8]) -> Option<usize>
  {
    seq.windows(motif.len()).position(|w| w == motif)
  }

/// Souris SGR 1006 : `ESC [ < b ; x ; y (M|m)`.
fn decoder_souris_sgr(seq: &[u8]) -> Option<(Event, usize)>
  {
    // seq commence par '<'
    let fin = seq.iter().position(|&c| c == b'M' || c == b'm')?;
    let corps = std::str::from_utf8(&seq[1..fin]).ok()?;
    let champs: Vec<&str> = corps.split(';').collect();
    if champs.len() < 3
      {
        return None;
      }
    let b: u32 = champs[0].parse().ok()?;
    let x: u16 = champs[1].parse().ok()?;
    let y: u16 = champs[2].parse().ok()?;
    let presse = seq[fin] == b'M';
    let bouton = match b & 0b11
      {
        0 => MouseButton::Left,
        1 => MouseButton::Middle,
        2 => MouseButton::Right,
        _ => return None,
      };
    let kind = if b & 64 != 0
      {
        if b & 1 == 0 { MouseEventKind::ScrollUp } else { MouseEventKind::ScrollDown }
      }
    else if b & 32 != 0
      {
        MouseEventKind::Drag(bouton)
      }
    else if presse
      {
        MouseEventKind::Down(bouton)
      }
    else
      {
        MouseEventKind::Up(bouton)
      };
    let mut mods = KeyModifiers::NONE;
    if b & 4 != 0 { mods |= KeyModifiers::SHIFT; }
    if b & 8 != 0 { mods |= KeyModifiers::ALT; }
    if b & 16 != 0 { mods |= KeyModifiers::CONTROL; }
    Some((
      Event::Mouse(MouseEvent { kind, column: x.saturating_sub(1), row: y.saturating_sub(1), modifiers: mods }),
      fin + 1 + 2, // +2 pour ESC [
    ))
  }

#[cfg(test)]
mod tests
  {
    use super::*;

    #[test]
    fn decode_texte_et_touches_simples()
      {
        let (evs, _) = decoder(b"a\r\x7f", false);
        assert_eq!(evs.len(), 3);
        assert!(matches!(&evs[0], Event::Key(k) if k.code == KeyCode::Char('a')));
        assert!(matches!(&evs[1], Event::Key(k) if k.code == KeyCode::Enter));
        assert!(matches!(&evs[2], Event::Key(k) if k.code == KeyCode::Backspace));
      }

    #[test]
    fn decode_ctrl_c_et_flèches_et_f1()
      {
        let (evs, _) = decoder(b"\x03\x1b[A\x1bOP", false);
        assert!(matches!(&evs[0], Event::Key(k) if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL)));
        assert!(matches!(&evs[1], Event::Key(k) if k.code == KeyCode::Up));
        assert!(matches!(&evs[2], Event::Key(k) if k.code == KeyCode::F(1)));
      }

    #[test]
    fn decode_souris_sgr_clic_gauche()
      {
        let (evs, _) = decoder(b"\x1b[<0;10;5M", false);
        match &evs[0]
          {
            Event::Mouse(m) =>
              {
                assert!(matches!(m.kind, MouseEventKind::Down(MouseButton::Left)));
                assert_eq!((m.column, m.row), (9, 4));
              }
            _ => panic!("souris attendue"),
          }
      }

    #[test]
    fn decode_bracketed_paste()
      {
        let (evs, _) = decoder(b"\x1b[200~colle moi\x1b[201~", false);
        assert!(matches!(&evs[0], Event::Paste(t) if t == "colle moi"));
      }

    #[test]
    fn une_sequence_tronquee_reste_en_attente()
      {
        let (evs, consommé) = decoder(b"a\x1b[", false);
        assert_eq!(evs.len(), 1);
        assert_eq!(consommé, 1, "le ESC [ tronqué ne doit pas être consommé");
      }
  }
