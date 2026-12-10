//! Implémentation du parseur VT (`vte`) pour [`Terminal`].
//!
//! Le parseur décompose le flux du shell en caractères, contrôles, séquences
//! CSI/ESC et messages OSC. `OSC 133` alimente l'état du shell (prompt,
//! commande, sortie, code retour) ; `OSC 0/2` alimente le titre.

use vte::{Params, Perform};

use super::grid::Couleur;
use super::{EtatShell, SourisMode, Terminal};

/// Lit le n-ième paramètre, en repliant sur `defaut` s'il est absent ou nul.
fn parametre(params: &Params, n: usize, defaut: u16, zero_autorise: bool) -> u16
  {
    params
      .iter()
      .nth(n)
      .and_then(|sous| sous.first().copied())
      .map(|v| if v == 0 && !zero_autorise { defaut } else { v })
      .unwrap_or(defaut)
  }

impl Terminal
  {
    fn sgr(&mut self, params: &Params)
      {
        let plats: Vec<u16> = params.iter().flat_map(|s| s.iter().copied()).collect();
        let mut i = 0;
        while i < plats.len()
          {
            match plats[i]
              {
                0 => self.reinitialiser_attributs(),
                1 => self.gras = true,
                3 => self.italique = true,
                5 => self.clignote = true,
                7 => self.inverse = true,
                22 => self.gras = false,
                23 => self.italique = false,
                25 => self.clignote = false,
                27 => self.inverse = false,
                30..=37 => self.avant = Couleur::Index((plats[i] - 30) as u8),
                39 => self.avant = Couleur::Defaut,
                40..=47 => self.arriere = Couleur::Index((plats[i] - 40) as u8),
                49 => self.arriere = Couleur::Defaut,
                90..=97 => self.avant = Couleur::Index((plats[i] - 90 + 8) as u8),
                100..=107 => self.arriere = Couleur::Index((plats[i] - 100 + 8) as u8),
                38 | 48 => {
                  let cible_avant = plats[i] == 38;
                  if plats.get(i + 1) == Some(&5)
                    {
                      let couleur = Couleur::Index(plats.get(i + 2).copied().unwrap_or(0) as u8);
                      if cible_avant { self.avant = couleur } else { self.arriere = couleur }
                      i += 2;
                    }
                  else if plats.get(i + 1) == Some(&2)
                    {
                      let couleur = Couleur::Rgb(
                        plats.get(i + 2).copied().unwrap_or(0) as u8,
                        plats.get(i + 3).copied().unwrap_or(0) as u8,
                        plats.get(i + 4).copied().unwrap_or(0) as u8,
                      );
                      if cible_avant { self.avant = couleur } else { self.arriere = couleur }
                      i += 4;
                    }
                }
                _ => {}
              }
            i += 1;
          }
      }

    fn mode(&mut self, params: &Params, prive: bool, actif: bool)
      {
        for valeur in params.iter().filter_map(|s| s.first().copied())
          {
            if !prive
              {
                if valeur == 7
                  {
                    self.autowrap = actif;
                  }
                continue;
              }
            match valeur
              {
                1 => self.curseur_appli = actif,
                6 => {
                  self.origine = actif;
                  self.grid.curseur_lig = if actif { self.zone_haut } else { 0 };
                  self.grid.curseur_col = 0;
                }
                25 => self.curseur_visible = actif,
                9 => self.souris = if actif { SourisMode::X10 } else { SourisMode::Aucune },
                1000 => self.souris = if actif { SourisMode::Bouton } else { SourisMode::Aucune },
                1002 => {
                  self.souris = if actif { SourisMode::BoutonMouvement } else { SourisMode::Aucune };
                }
                1003 => self.souris = if actif { SourisMode::Mouvement } else { SourisMode::Aucune },
                1006 => self.souris_sgr = actif,
                1015 => self.souris_utf8 = actif,
                2004 => self.paste_bracketed = actif,
                47 | 1047 | 1049 => self.ecran_alterne(actif),
                _ => {}
              }
          }
      }

    fn osc_133(&mut self, params: &[&[u8]])
      {
        let action = params.get(1).and_then(|p| p.first()).copied();
        match action
          {
            Some(b'B') => {
              self.etat = EtatShell::Prompt;
              self.col_commande = self.grid.curseur_col;
            }
            Some(b'C') => {
              self.etat = EtatShell::Commande;
              self.premiere_sortie = None;
              self.derniere_erreur = None;
            }
            Some(b'D') => {
              let code = params
                .get(2)
                .and_then(|p| std::str::from_utf8(p).ok())
                .and_then(|s| s.trim().parse::<i32>().ok());
              self.dernier_statut = code;
              self.instant_statut = Some(crate::providers::heure());
              if code.is_some_and(|c| c != 0)
                {
                  self.derniere_erreur = self.premiere_sortie.take();
                }
              else
                {
                  self.premiere_sortie = None;
                }
            }
            _ => {}
          }
      }

    /// Traite l'OSC privé `1337;Bashop;user=…;priv=…` (reprise sous `sudo -i`).
    fn osc_prive(&mut self, params: &[&[u8]])
      {
        if params.get(1).and_then(|p| std::str::from_utf8(p).ok()) != Some("Bashop")
          {
            return;
          }
        for champ in params.iter().skip(2)
          {
            let Ok(texte) = std::str::from_utf8(champ)
              else
                {
                  continue;
                };
            if let Some(nom) = texte.strip_prefix("user=")
              {
                if !nom.is_empty()
                  {
                    self.utilisateur = Some(nom.to_string());
                  }
              }
            else if let Some(niveau) = texte.strip_prefix("priv=")
              {
                self.privilege = Some(match niveau
                  {
                    "root" => crate::detect::Privilege::Root,
                    "wheel" => crate::detect::Privilege::Wheel,
                    _ => crate::detect::Privilege::Classique,
                  });
              }
          }
      }
  }

impl Perform for Terminal
  {
    fn print(&mut self, c: char)
      {
        self.imprimer(c);
      }

    fn execute(&mut self, byte: u8)
      {
        match byte
          {
            b'\n' | 0x0b | 0x0c => self.nouvelle_ligne(),
            b'\r' => self.grid.curseur_col = 0,
            b'\t' => {
              let suivant = (self.grid.curseur_col + 8) / 8 * 8;
              self.grid.curseur_col = suivant.min(self.grid.largeur.saturating_sub(1));
            }
            0x08 => self.bouger_col(-1),
            0x07 => {}
            _ => {}
          }
      }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], _ignore: bool, action: char)
      {
        let prive = intermediates.contains(&b'?');
        match action
          {
            'A' => self.bouger_lig(-(parametre(params, 0, 1, false) as i32)),
            'B' => self.bouger_lig(parametre(params, 0, 1, false) as i32),
            'C' => self.bouger_col(parametre(params, 0, 1, false) as i32),
            'D' => self.bouger_col(-(parametre(params, 0, 1, false) as i32)),
            'G' => self.grid.curseur_col = (parametre(params, 0, 1, false) - 1).min(self.grid.largeur.saturating_sub(1)),
            'd' => {
              let base = if self.origine { self.zone_haut } else { 0 };
              let lig = base.saturating_add(parametre(params, 0, 1, false).saturating_sub(1));
              self.grid.curseur_lig = self.borner_lig(lig);
            }
            'H' | 'f' => {
              let base = if self.origine { self.zone_haut } else { 0 };
              let lig = base.saturating_add(parametre(params, 0, 1, false).saturating_sub(1));
              self.grid.curseur_lig = self.borner_lig(lig);
              self.grid.curseur_col = (parametre(params, 1, 1, false) - 1).min(self.grid.largeur.saturating_sub(1));
            }
            'J' => self.effacer_ecran_mode(parametre(params, 0, 0, true)),
            'K' => self.effacer_ligne_mode(parametre(params, 0, 0, true)),
            'P' => {
              let n = parametre(params, 0, 1, false);
              let modele = self.cellule_effacement();
              let lig = self.grid.curseur_lig;
              let col = self.grid.curseur_col;
              self.grid.supprimer_caracteres(lig, col, n, modele);
            }
            '@' => {
              let n = parametre(params, 0, 1, false);
              let modele = self.cellule_effacement();
              let lig = self.grid.curseur_lig;
              let col = self.grid.curseur_col;
              self.grid.inserer_caracteres(lig, col, n, modele);
            }
            'r' => {
              let haut = parametre(params, 0, 1, false).saturating_sub(1);
              let bas = parametre(params, 1, self.grid.hauteur, false).saturating_sub(1);
              self.definir_zone(haut, bas);
            }
            'S' => {
              for _ in 0..parametre(params, 0, 1, false)
                {
                  let (haut, bas) = (self.zone_haut, self.zone_bas);
                  self.grid.defiler_zone_haut(haut, bas, false);
                }
            }
            'T' => {
              let haut = self.zone_haut;
              let bas = self.zone_bas;
              for _ in 0..parametre(params, 0, 1, false)
                {
                  self.grid.defiler_zone_bas(haut, bas);
                }
            }
            'L' => {
              let n = parametre(params, 0, 1, false);
              let modele = self.cellule_effacement();
              let lig = self.grid.curseur_lig;
              let (haut, bas) = (self.zone_haut, self.zone_bas);
              self.grid.inserer_lignes(lig, n, haut, bas, modele);
            }
            'M' => {
              let n = parametre(params, 0, 1, false);
              let modele = self.cellule_effacement();
              let lig = self.grid.curseur_lig;
              let (haut, bas) = (self.zone_haut, self.zone_bas);
              self.grid.supprimer_lignes(lig, n, haut, bas, modele);
            }
            'm' => self.sgr(params),
            'h' => self.mode(params, prive, true),
            'l' => self.mode(params, prive, false),
            's' => self.sauver_curseur(),
            'u' => self.restaurer_curseur(),
            'n' => match parametre(params, 0, 0, true)
              {
                5 => self.repondre(b"\x1b[0n"),
                6 => {
                  let reponse = format!("\x1b[{};{}R", self.grid.curseur_lig + 1, self.grid.curseur_col + 1);
                  self.repondre(reponse.as_bytes());
                }
                _ => {}
              },
            'c' => {
              if intermediates.contains(&b'>')
                {
                  self.repondre(b"\x1b[>0;0;0c");
                }
              else
                {
                  self.repondre(b"\x1b[?1;2c");
                }
            }
            'q' if intermediates.contains(&b' ') => {
              self.curseur_forme = Some(parametre(params, 0, 0, true) as u8);
            }
            'X' => {
              let n = parametre(params, 0, 1, false);
              let lig = self.grid.curseur_lig;
              let modele = self.cellule_effacement();
              for col in self.grid.curseur_col..(self.grid.curseur_col + n).min(self.grid.largeur)
                {
                  self.grid.poser(lig, col, modele);
                }
            }
            _ => {}
          }
      }

    fn esc_dispatch(&mut self, intermediates: &[u8], _ignore: bool, byte: u8)
      {
        if intermediates == b"("
          {
            match byte
              {
                b'0' => self.jeu_dec = true,
                b'B' => self.jeu_dec = false,
                _ => {}
              }
            return;
          }
        match byte
          {
            b'D' => self.index(),
            b'M' => self.index_reverse(),
            b'E' => {
              self.grid.curseur_col = 0;
              self.nouvelle_ligne();
            }
            b'7' => self.sauver_curseur(),
            b'8' => self.restaurer_curseur(),
            b'c' => {
              let modele = self.cellule_effacement();
              self.grid.effacer_ecran(modele);
              self.grid.curseur_lig = 0;
              self.grid.curseur_col = 0;
              self.reinitialiser_attributs();
            }
            _ => {}
          }
      }

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell: bool)
      {
        match params.first().and_then(|p| std::str::from_utf8(p).ok())
          {
            Some("0") | Some("2") => {
              if let Some(titre) = params.get(1).and_then(|p| std::str::from_utf8(p).ok())
                {
                  self.titre = titre.to_string();
                }
            }
            Some("133") => self.osc_133(params),
            Some("1337") => self.osc_prive(params),
            Some("52") => {
              // Relai vers l'hôte (session imbriquée ssh) : on reconstruit la
              // séquence brute pour la remonter telle quelle.
              let mut seq = b"\x1b]52;".to_vec();
              for p in params.iter().skip(1)
                {
                  seq.extend_from_slice(p);
                  seq.push(b';');
                }
              if seq.last() == Some(&b';')
                {
                  seq.pop();
                }
              seq.extend_from_slice(b"\x1b\\");
              self.a_relayer_osc52.push(seq);
              let demande = params.get(2).map(|p| p.as_ref()) == Some(b"?".as_slice());
              if demande
                {
                  self.demande_presse_papier = true;
                }
            }
            _ => {}
          }
      }
  }

#[cfg(test)]
mod tests
  {
    use super::*;

    fn alimenter(term: &mut Terminal, octets: &[u8])
      {
        let mut parser = vte::Parser::new();
        term.alimenter(&mut parser, octets);
      }

    #[test]
    fn l_osc_prive_fixe_l_identite_et_le_privilege()
      {
        let mut term = Terminal::nouveau(20, 4);
        alimenter(&mut term, b"\x1b]1337;Bashop;user=root;priv=root\x07");
        assert_eq!(term.utilisateur.as_deref(), Some("root"));
        assert_eq!(term.privilege, Some(crate::detect::Privilege::Root));
      }

    #[test]
    fn un_osc_prive_etranger_est_ignore()
      {
        let mut term = Terminal::nouveau(20, 4);
        alimenter(&mut term, b"\x1b]1337;Autre;user=x;priv=root\x07");
        assert_eq!(term.utilisateur, None);
      }

    #[test]
    fn lecran_alterne_restaure_le_contenu()
      {
        let mut term = Terminal::nouveau(10, 3);
        alimenter(&mut term, b"bonjour");
        alimenter(&mut term, b"\x1b[?1049h");
        assert!(!term.grid.texte_ligne(0).contains("bonjour"));
        alimenter(&mut term, b"\x1b[?1049l");
        assert!(term.grid.texte_ligne(0).contains("bonjour"));
      }

    #[test]
    fn le_suivi_souris_suit_les_decset()
      {
        let mut term = Terminal::nouveau(10, 3);
        assert!(!term.suivi_souris());
        alimenter(&mut term, b"\x1b[?1002h\x1b[?1006h");
        assert!(term.suivi_souris());
        assert_eq!(term.souris, SourisMode::BoutonMouvement);
        assert!(term.souris_sgr);
        alimenter(&mut term, b"\x1b[?1002l");
        assert!(!term.suivi_souris());
      }

    #[test]
    fn l_encodage_souris_seul_n_active_pas_le_suivi()
      {
        let mut term = Terminal::nouveau(10, 3);
        alimenter(&mut term, b"\x1b[?1006h\x1b[?1015h");
        assert!(!term.suivi_souris());
        assert_eq!(term.souris, SourisMode::Aucune);
      }

    #[test]
    fn le_collage_encadre_suit_le_decset()
      {
        let mut term = Terminal::nouveau(10, 3);
        assert!(!term.paste_bracketed);
        alimenter(&mut term, b"\x1b[?2004h");
        assert!(term.paste_bracketed);
      }

    #[test]
    fn csi_p_supprime_des_caracteres_a_partir_du_curseur()
      {
        let mut term = Terminal::nouveau(10, 2);
        alimenter(&mut term, b"ABCDEF");
        alimenter(&mut term, b"\r\x1b[2C\x1b[2P");
        assert_eq!(term.grid.texte_ligne(0), "ABEF      ");
      }

    #[test]
    fn csi_arobase_insere_des_caracteres_au_curseur()
      {
        let mut term = Terminal::nouveau(10, 2);
        alimenter(&mut term, b"ABCDEF");
        alimenter(&mut term, b"\r\x1b[2C\x1b[2@");
        assert_eq!(term.grid.texte_ligne(0), "AB  CDEF  ");
      }

    #[test]
    fn la_premiere_ligne_d_erreur_est_copiee_avec_le_code()
      {
        let mut term = Terminal::nouveau(80, 5);
        term.commande_lancee = "ls /nope".to_string();
        alimenter(&mut term, b"\x1b]133;C\x1b\\");
        alimenter(&mut term, b"ls /nope\r\nls: cannot access '/nope': No such file or directory\r\n");
        assert_eq!(term.derniere_erreur, None);
        alimenter(&mut term, b"\x1b]133;D;2\x1b\\");
        assert_eq!(term.dernier_statut, Some(2));
        assert_eq!(
          term.derniere_erreur.as_deref(),
          Some("ls: cannot access '/nope': No such file or directory"),
        );
      }

    #[test]
    fn une_commande_reussie_ne_conserve_pas_de_message()
      {
        let mut term = Terminal::nouveau(80, 5);
        term.commande_lancee = "echo bonjour".to_string();
        alimenter(&mut term, b"\x1b]133;C\x1b\\");
        alimenter(&mut term, b"echo bonjour\r\nbonjour\r\n");
        alimenter(&mut term, b"\x1b]133;D;0\x1b\\");
        assert_eq!(term.dernier_statut, Some(0));
        assert_eq!(term.derniere_erreur, None);
      }

    #[test]
    fn l_echo_de_la_commande_n_est_pas_pris_pour_une_erreur()
      {
        let mut term = Terminal::nouveau(80, 5);
        term.commande_lancee = "true".to_string();
        alimenter(&mut term, b"\x1b]133;C\x1b\\");
        alimenter(&mut term, b"true\r\n");
        alimenter(&mut term, b"\x1b]133;D;1\x1b\\");
        assert_eq!(term.derniere_erreur, None);
      }

    #[test]
    fn une_nouvelle_commande_efface_l_erreur_precedente()
      {
        let mut term = Terminal::nouveau(40, 5);
        term.derniere_erreur = Some("ancienne erreur".to_string());
        alimenter(&mut term, b"\x1b]133;C\x1b\\");
        assert_eq!(term.derniere_erreur, None);
      }

    #[test]
    fn l_echo_prefixe_par_le_prompt_est_ignore()
      {
        let mut term = Terminal::nouveau(80, 5);
        alimenter(&mut term, b"user$ ");
        alimenter(&mut term, b"\x1b]133;B\x1b\\");
        term.commande_lancee = "ls /nope".to_string();
        alimenter(&mut term, b"\x1b]133;C\x1b\\");
        alimenter(&mut term, b"ls /nope\r\nls: no such file\r\n");
        alimenter(&mut term, b"\x1b]133;D;2\x1b\\");
        assert_eq!(term.derniere_erreur.as_deref(), Some("ls: no such file"));
      }

    #[test]
    fn l_erreur_est_capturee_meme_quand_l_ecran_defile()
      {
        let mut term = Terminal::nouveau(80, 3);
        alimenter(&mut term, b"motd-1\r\nmotd-2\r\nmotd-3\r\n");
        term.commande_lancee = "ls /nope".to_string();
        alimenter(&mut term, b"\x1b]133;C\x1b\\");
        alimenter(&mut term, b"ls /nope\r\n");
        alimenter(&mut term, b"BOOM: no such file\r\n");
        alimenter(&mut term, b"\x1b]133;D;2\x1b\\");
        assert_eq!(term.derniere_erreur.as_deref(), Some("BOOM: no such file"));
      }

    #[test]
    fn la_zone_de_defilement_limite_le_scroll_et_l_historique()
      {
        let mut term = Terminal::nouveau(6, 3);
        alimenter(&mut term, b"1\r\n2\r\n3");
        alimenter(&mut term, b"\x1b[2;3r");
        alimenter(&mut term, b"\x1b[3;1H\n");
        assert!(term.grid.texte_ligne(0).starts_with('1'), "hors zone intacte");
        assert!(term.grid.texte_ligne(1).starts_with('3'), "la ligne basse remonte dans la zone");
        assert_eq!(term.grid.texte_ligne(2).trim(), "", "la ligne basse est vidée");
        assert_eq!(term.grid.arriere_plan_len(), 0, "marge haute ≠ 0 : pas d'historique");
      }

    #[test]
    fn le_defilement_plein_ecran_alimente_l_historique()
      {
        let mut term = Terminal::nouveau(4, 2);
        alimenter(&mut term, b"1\r\n2\r\n3");
        assert_eq!(term.grid.arriere_plan_len(), 1);
      }

    #[test]
    fn l_ecran_alterne_ne_pollue_pas_l_historique()
      {
        let mut term = Terminal::nouveau(4, 3);
        assert!(!term.en_plein_ecran());
        alimenter(&mut term, b"\x1b[?1049h");
        assert!(term.en_plein_ecran());
        alimenter(&mut term, b"1\r\n2\r\n3\r\n4\r\n");
        assert_eq!(term.grid.arriere_plan_len(), 0, "aucun historique en plein écran");
      }

    #[test]
    fn csi_l_insere_et_csi_m_supprime_des_lignes()
      {
        let mut term = Terminal::nouveau(6, 4);
        alimenter(&mut term, b"1\r\n2\r\n3\r\n4");
        alimenter(&mut term, b"\x1b[2;1H");
        alimenter(&mut term, b"\x1b[L");
        assert!(term.grid.texte_ligne(0).starts_with('1'));
        assert_eq!(term.grid.texte_ligne(1).trim(), "");
        assert!(term.grid.texte_ligne(2).starts_with('2'));
        assert!(term.grid.texte_ligne(3).starts_with('3'));
        alimenter(&mut term, b"\x1b[M");
        assert!(term.grid.texte_ligne(1).starts_with('2'), "la suppression remonte les lignes");
      }

    #[test]
    fn csi_s_et_csi_t_font_defiler_la_zone()
      {
        let mut term = Terminal::nouveau(6, 3);
        alimenter(&mut term, b"1\r\n2\r\n3");
        alimenter(&mut term, b"\x1b[S");
        assert!(term.grid.texte_ligne(0).starts_with('2'));
        assert!(term.grid.texte_ligne(1).starts_with('3'));
        assert_eq!(term.grid.texte_ligne(2).trim(), "");
        alimenter(&mut term, b"\x1b[T");
        assert_eq!(term.grid.texte_ligne(0).trim(), "");
        assert!(term.grid.texte_ligne(1).starts_with('2'));
      }

    #[test]
    fn le_decckm_et_le_decom_sont_suivis()
      {
        let mut term = Terminal::nouveau(10, 5);
        assert!(!term.curseur_appli);
        assert!(!term.origine);
        alimenter(&mut term, b"\x1b[?1h\x1b[?6h");
        assert!(term.curseur_appli);
        assert!(term.origine);
        alimenter(&mut term, b"\x1b[?1l\x1b[?6l");
        assert!(!term.curseur_appli);
        assert!(!term.origine);
      }

    #[test]
    fn les_reponses_da_et_dsr_sont_emises()
      {
        let mut term = Terminal::nouveau(10, 5);
        alimenter(&mut term, b"\x1b[c");
        assert_eq!(term.prendre_reponses(), b"\x1b[?1;2c".to_vec());
        alimenter(&mut term, b"\x1b[3;4H\x1b[6n");
        assert_eq!(term.prendre_reponses(), b"\x1b[3;4R".to_vec());
        alimenter(&mut term, b"\x1b[5n");
        assert_eq!(term.prendre_reponses(), b"\x1b[0n".to_vec());
      }

    #[test]
    fn le_jeu_dec_traduit_les_caracteres_de_bornes()
      {
        let mut term = Terminal::nouveau(10, 2);
        alimenter(&mut term, b"\x1b(0q\x1b(Bq");
        let ligne: Vec<char> = term.grid.texte_ligne(0).chars().collect();
        assert_eq!(term.grid.curseur_col, 2);
        assert_eq!(term.grid.texte_ligne(0).chars().next(), Some('─'));
        assert_ne!(term.grid.texte_ligne(0).chars().nth(1), Some('─'));
        let _ = ligne;
      }

    #[test]
    fn l_osc_52_de_lecture_est_marque()
      {
        let mut term = Terminal::nouveau(10, 5);
        alimenter(&mut term, b"\x1b]52;c;?\x07");
        assert!(term.demande_presse_papier);
        assert!(term.prendre_reponses().is_empty());
      }

    #[test]
    fn les_osc_52_sont_reconstruits_pour_relai_vers_le_hote()
      {
        let mut term = Terminal::nouveau(10, 5);
        // Copie : OSC 52 ; c ; <base64> ST
        alimenter(&mut term, b"\x1b]52;c;aGVsbG8=\x1b\\");
        // Demande : OSC 52 ; c ; ? BEL
        alimenter(&mut term, b"\x1b]52;c;?\x07");
        let relaye = std::mem::take(&mut term.a_relayer_osc52);
        assert_eq!(relaye.len(), 2, "copie + demande doivent être relayées");
        assert_eq!(relaye[0], b"\x1b]52;c;aGVsbG8=\x1b\\".to_vec(), "séquence brute reconstruite");
        assert_eq!(relaye[1], b"\x1b]52;c;?\x1b\\".to_vec());
        assert!(term.demande_presse_papier, "la demande reste signalée aussi");
      }

    #[test]
    fn la_forme_du_curseur_est_retnote()
      {
        let mut term = Terminal::nouveau(10, 5);
        alimenter(&mut term, b"\x1b[5 q");
        assert_eq!(term.curseur_forme, Some(5));
      }
  }
