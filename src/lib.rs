//! Bashop — cadre terminal permanent et prompt thémé, multi-shell et multi-OS.
//!
//! Le projet est un hôte PTY (mini-multiplexeur) : il prend possession du
//! terminal, lance le shell dans un pseudo-terminal et dessine trois lignes
//! figées (`term_stat`, `term_prompt`, `term_context`) autour d'une zone
//! centrale émulée où vit le shell.
//!
//! La référence de conception complète est `Docs/SPEC.md`. Ce module ne pose que
//! l'arborescence et les types fondateurs du jalon M0.

/// Version publiée, figée à la compilation (`CARGO_PKG_VERSION`).
pub const BASHOP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Statut de la release (Alpha, Beta, Release, Stable…).
pub const BASHOP_STATUS: &str = "Release";

/// Date de dernière mise à jour, format `jj-mm-yyyy`.
pub const BASHOP_DATE: &str = "28-12-2026";

pub mod bootstrap;
pub mod cli;
pub mod config;
pub mod config_ui;
pub mod detect;
pub mod entree;
pub mod frame;
pub mod host;
pub mod infos;
pub mod install;
pub mod keymap;
pub mod lexer;
pub mod observe;
pub mod providers;
pub mod restauration;
pub mod run;
pub mod safety;
pub mod shells;
pub mod term;
pub mod temps;
pub mod theme;
pub mod top;
