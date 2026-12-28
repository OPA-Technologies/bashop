# SPEC.md — Bashop

Source unique de la conception. Toute décision structurante (cadre, keymap,
thèmes, `~/.opshellrc`, index de distribution) est consignée ici avant
implémentation. En cas de contradiction entre le code et ce document, ce
document fait foi : on corrige le code ou on amende ce document, jamais les
deux à moitié.

## 1. Objet

Bashop est un **cadre terminal permanent à 3 lignes** enveloppant un shell
interactif : une ligne d'état, une zone centrale émulée, une ligne de contexte.
Il fonctionne de façon homogène sur les shells usuels (`bash`, `zsh`, `sh`,
PowerShell, `cmd`) et sur plusieurs OS (Linux, FreeBSD, Windows, DSM/SRM).

Produit en Rust (edition 2024, `rust-version = 1.88`), licence
GPL-3.0-or-later, crate `bashop` (lib + bin). Version courante : `1.3.2`,
statut `Release` (constantes `BASHOP_*` dans `src/lib.rs`).

## 2. Positionnement et modèle d'exécution

Bashop **prend possession du terminal** (TTY) et se comporte comme un
**mini-multiplexeur** doté d'un **émulateur VT** pour la zone centrale. Le
shell tourne dans un pseudo-terminal enfant.

- **Modèle B** : le shell conserve l'édition de ligne native ; Bashop **observe**
  les frappes sans les accaparer. Il n'y a pas de réimplémentation de
  l'édition.
- **Détection d'état du shell** : `OSC 133` (marqueurs prompt / commande /
  sortie) en priorité, **repli « idle »** (silence détecté) pour les shells
  sans OSC 133 (`cmd.exe`).
- **Coexistence** : Bashop doit fonctionner sous `tmux`/`screen` et en mode
  **dégradé** si un vrai multiplexeur occupe déjà le terminal.
- **Cadre toujours visible** : la ligne d'état et la ligne de contexte restent
  affichées même pendant `vi`, `less`, `man`.
- **Pane fidèle (modèle tmux)** : la zone centrale est un vrai émulateur VT — le
  cadre reste vivant pendant une application plein écran et l'application en
  garde le **contrôle total** (pas de blocage). Sont émulés : les **zones de
  défilement** (`DECSTBM`) avec défilement `SU`/`SD` (`CSI S`/`CSI T`) et
  insertion/suppression de lignes `IL`/`DL` (`CSI L`/`CSI M`) ; l'**écran
  alterné** (`DECSET 1049`/`1047`/`47`), qui sauvegarde et restaure grille et
  curseur **sans polluer le scrollback** ; `DECCKM` (curseur applicatif),
  `DECOM` (origine), les **jeux de caractères** (`ESC ( 0` / `ESC ( B`) ; les
  **réponses** `DA` (`CSI c`) et `DSR` (`CSI 6n`) ; le relais du **titre**
  (`OSC 0`/`OSC 2`) et de la **forme du curseur** (`CSI q`).
- **Environnement du shell enfant** : le shell lancé par le cadre émule un
  démarrage **login + interactif** — il source `/etc/profile`, le premier de
  `~/.bash_profile` / `~/.bash_login` / `~/.profile`, puis `/etc/bash.bashrc`
  (`/etc/bashrc`) et `~/.bashrc` — afin que variables d'environnement, fonctions
  **et alias** de l'utilisateur soient disponibles. `PS1`/`PROMPT_COMMAND` sont
  ensuite reposés par Bashop (les réglages de prompt des rc sont neutralisés).
  Réserve connue : si un profil de connexion source déjà `~/.bashrc` (défaut
  Ubuntu), celui-ci peut être lu deux fois (alias idempotents ; un `PATH` mal
  gardé peut être dupliqué).

### 2.1 Anti-nidification et reprise de session

Bashop est branché par **injection dans les rc** des shells (`bashop install`
pose un bloc **idempotent** délimité `# >>> bashop >>>` … `# <<< bashop <<<`).
Avant de lancer `bashop run`, la bootstrap vérifie quatre choses :

0. **Console physique** : si `tty` est une console kernel ou une ligne série
   (`/dev/ttyv*` FreeBSD, `/dev/tty[0-9]*` Linux, `/dev/console`,
   `/dev/ttyS*`/`/dev/ttyu*`/`/dev/cua*`, ou « not a tty » sans terminal), le
   bloc pose `BASHOP_DISABLE=1` : le cadre **ne se lance pas** et le `PS1` natif
   du rc de l'utilisateur est conservé (les consoles kernel — ex. `ttyv0`
   FreeBSD même avec `TERM=xterm` — n'offrent pas truecolor ni souris SGR).
   Les pty (`/dev/ttyp*` FreeBSD, `/dev/pts/*` Linux, `/dev/ttys*` macOS) ne
   matchent pas : Bashop se lance normalement en SSH.
1. **Voie rapide (env)** : `BASHOP_ACTIVE=1` est transmis au shell enfant ; sa
   simple présence suffit à ne pas relancer le cadre (couvre aussi Windows).
2. **Remontée du parent** : `sudo -i` / `su -` réinitialisent l'environnement
   (donc effacent `BASHOP_ACTIVE`) ; on remonte la chaîne des processus parents
   (`/proc/<pid>/status` sous Linux, `ps -o ppid=`/`ps -o comm=` ailleurs) et on
   s'arrête dès qu'un ancêtre est un binaire `bashop`. **C'est ce test qui
   empêche le double cadre sous `sudo -i`.**
3. **Multiplexeur** : sous `tmux`/`screen` (variables `TMUX`/`STY`), le cadre est
   **désactivé** (mode dégradé) : le shell garde son prompt natif.

`bashop run` **refuse** également de démarrer s'il détecte une nidification
(cas d'un lancement manuel depuis un shell déjà encadré).

Sous `sudo -i`/`su -`, le nouveau shell **reprend la session** (il n'ouvre pas
un cadre imbriqué). L'environnement est réinitialisé (donc `BASHOP_ACTIVE`
disparaît), mais un ancêtre `bashop` subsiste : la commande interne
`bashop _nested` le détecte. Le shell de connexion reçoit alors le prompt
épinglé et les marqueurs `OSC 133` par `eval "$(bashop prompt --shell <s>)"`,
ce qui évite d'ouvrir un second cadre tout en gardant le cadre parent
réactualisé. Son `precmd` publie un OSC privé
`ESC ] 1337 ; Bashop ; user=<u> ; priv=<root|wheel|classique> BEL` : le cadre
adopte aussitôt l'identité et le thème correspondants (`term_stat` affiche le
`user@host` réel, `term_context` le badge `ROOT!`, et les **deux lignes
`term_*`** passent au fond rouge du thème `root` ; la zone centrale, dont le
fond est fixé par l'`OSC 11` initial, reste inchangée). Le privilège est
recalculé à chaque démarrage de shell, jamais par fork à chaque prompt.

Deux points d'injection coopèrent : le bloc utilisateur (`~/.bashrc`,
`~/.zshrc`) pour l'utilisateur lui-même, et — sous Linux — le **bloc système**
`bashop install --system` (`/etc/profile.d/bashop.sh`) pour le shell de
connexion **root** de `sudo -i` (qui ne lit pas le rc de l'utilisateur). Le
bloc système est **inerte** hors `sudo -i` : il exige `bashop _nested` et un
`bashop` présent dans le `PATH` de root (installation système recommandée).

## 3. Cadre (3 lignes)

Pour un terminal de `N` lignes :

| Ligne     | Nom            | Contenu |
|-----------|----------------|---------|
| 1         | `term_stat`    | état général (voir §3.1) |
| 2..N-1    | zone centrale  | sortie du shell, émulée sur `N-2` lignes |
| N-1       | `term_prompt`  | prompt du shell (voir §3.3) |
| N         | `term_context` | contexte dynamique (voir §3.2) |

`term_prompt` (N-1) et `term_context` (N) forment le bas du cadre ; la zone
centrale démarre à la ligne 2. La zone centrale a donc `N-2` lignes visibles.

### 3.1 `term_stat` (ligne 1)

- Gauche : `OS + flavor`.
- Centre : `user@host` avec `[FQDN IP]` (FQDN et IP réelle entre crochets), puis
  le **tty entre parenthèses en troisième position** (`(pts/3)`), sans le préfixe
  `/dev/` ; omis si la session n'a pas de tty. Sur terminal étroit, le bracket
  `[FQDN IP]` est sacrifié **avant** le tty (jamais l'inverse) : le tty reste
  visible même à 80 colonnes.
- Droite : drapeau pays + `[code pays]`, date et heure locales.
- Extra compact : heure UTC au format **jour/mois heure:minute**.
- Le FQDN privilégie `hostname -f`, puis `hostname -d`, `dnsdomainname` et
  `/etc/resolv.conf` (domaine/localisé), sans jamais revenir à un hôte nu si un
  domaine est résoluble.
- En **mode capture** (secret), chaque fragment (gauche, centre, droite) passe
  par `providers::masquer` **avant** la répartition : le nom d'hôte, le FQDN,
  l'IP et les secrets y sont masqués comme dans la zone centrale, de sorte que
  `term_stat` reste synchronisé avec la bascule `F2`. La répartition s'appuie
  sur le texte déjà masqué, donc la ligne conserve toujours la pleine largeur
  (le masque IPv4 `x.x.x.x` ne décale plus le bord droit).
- La répartition (`repartir`) raisonne en **colonnes d'affichage**
  (`unicode-width`) : la ligne occupe exactement la largeur du terminal, glyphes
  larges (drapeau pays, emoji) compris.
- Style par défaut : fond B1 `#2E3440`, texte F1 `#E6EDF3`, gras.

### 3.2 `term_context` (dernière ligne)

Barre pleine largeur à trois zones :

1. **Gauche — commandes/raccourcis** : `F1-Help`, le libellé de `F2`
   (dynamique : `F2-Hide Secret` quand la capture est on, `F2-Show Secret`
   sinon), `F3-Man`, puis les options découvertes. La suggestion fantôme n'y
   figure pas : elle est déjà dessinée en gris après le curseur, sur la ligne
   de saisie.
2. **Centre — code retour** : `✓ ok` en **vert** si `0`, `✗ N` en **rouge**
   sinon ; le préfixe `ROOT!` est ajouté sous bascule root. En cas d'échec
   (code non nul), la **première ligne** du message d'erreur est recopiée après
   le code (`✗ N — message`). Copie **purement observationnelle** : la sortie
   réelle du shell, son code retour et ses redirections ne sont jamais altérés.
   À droite du code, des **badges discrets** signalent `⛶ plein écran` tant
   qu'une application occupe l'écran alterné, et `⇢ distant` lorsqu'une
   connexion distante (`ssh`/`telnet`) est en cours (voir §5).
3. **Droite — compteurs système** compacts (réseau / io / mémoire / cpu),
   rafraîchis à chaque tick (`REFRESH_MS`, défaut **0,5 s** — voir §10), en
   **colonnes de largeur fixe** alignées à
   droite (chaque débit sur **12 caractères fixes**, en **bits/s** — base 1000 :
   valeur au format `xyz.0` sur 5 caractères + unité sur 6 caractères fixes
   `bit/s `/`Kbit/s`/`Mbit/s`/`Gbit/s` ; `MEM`/`CPU` sur 3 + `%`) : la zone
   garde toujours la même largeur, aucun yoyo quand les valeurs ou l'unité
   changent.
   Ordre des compteurs : **Net ↓/↑, IO ↓/↑ (lecture/écriture), MEM, CPU**.
   Sources par OS : **Linux** = `/proc/stat`, `/proc/meminfo`,
   `/proc/diskstats`, `/proc/net/dev` ; **FreeBSD** = `sysctl`
   (`kern.cp_time`, `hw.physmem` + `vm.stats.vm.v_*`, `kern.devstat.all`
   parsé en binaire) et `netstat -ibn` (lignes `<Link#N>` uniquement) ; autres
   OS = 0.

Style par défaut : fond B2 `#2E3440` (identique au reste du cadre), texte F1
`#E6EDF3`, gras. Surchargeable avec `CONTEXT_FG`/`CONTEXT_BG` (voir §10).

### 3.3 `term_prompt` (avant-dernière ligne)

Composants, dans l'ordre : **heure de début de commande** (`HH:MM:SS`, capturée à
l'affichage du prompt), **numéro d'historique** entre parenthèses (italique),
`user@host`, chemin **absolu**, invite (flèche grasse). Le suffixe est cadré à
**gauche** sur sa largeur normalisée, de sorte qu'il colle au chemin (un seul
espace) sans décaler le curseur.

- **Fond commun au cadre** : la couleur de fond par défaut du terminal est fixée
  à celle des trois lignes (via `OSC 11`, rétablie à la sortie par `OSC 110`) ;
  le prompt partage donc le fond de `term_stat` et `term_context`. Cette couleur
  provient de la **palette de prompt** : `PROMPT_BG` personnalisé, sinon le fond
  du thème. Le **préfixe** du prompt (heure, `user@host`, chemin, numéro,
  suffixe) porte en outre explicitement le fond de la palette (comme
  `term_stat`/`term_context`, couleurs conservées) et une **réinitialisation
  complète** précède la saisie : seule l'invite est en surbrillance, le texte
  tapé par l'utilisateur garde le fond par défaut. Le fond n'est posé qu'**après**
  l'effacement de fin de ligne, de sorte que cet effacement se fait sur le fond
  par défaut et ne surligne pas le reste de la ligne.
- **Accent du prompt** : `user@host` et le suffixe sont colorés par
  `PROMPT_FG` (l'accent), sur le fond de la palette. L'heure, le numéro
  d'historique et le chemin gardent leurs rôles de couleurs, choisies
  **saturées** pour rester lisibles malgré l'éclaircissement sous `wheel`
  (voir §5).
- **Mode capture** : le masquage de la zone centrale remplace le nom d'hôte par
  des `#` **à longueur constante**, ce qui préserve la mise en forme de la ligne
  (fond du prompt et couleurs des segments restent visibles, hôte masqué).

- **Épinglé sur l'avant-dernière ligne** : le curseur du shell est repositionné
  sur la dernière ligne de sa zone (juste au-dessus de `term_context`) à chaque
  prompt.

- **Une seule ligne physique**, toujours.
- Pendant la saisie, **défilement horizontal ponctuel** de la zone de saisie.
- Après validation, **se rétracte en une seule entrée d'historique**.
- L'**édition native** du shell reste complète au rappel (flèches, `Ctrl+A`,
  etc.).
- Le mode **mono-ligne** est forcé côté shell :
  - bash : `horizontal-scroll-mode on` (forcer la valeur `HISTFILESIZE`
    d'affichage) ;
  - zsh : `setopt singlelinezle` ;
  - PowerShell : PSReadLine en mode ligne unique ;
  - `cmd.exe` : comportement natif mono-ligne.

## 4. Keymap

Actif **uniquement au prompt** (état détecté). Dès qu'une commande est en
cours d'exécution, **toutes** les touches sont transmises au shell/au programme,
sauf **PagePréc/PageSuiv** qui pilotent le défilement de la zone centrale.

| Touche     | Action |
|------------|--------|
| `F1`       | Aide rapide de la commande en cours de saisie : `--help` d'abord (fork borné), sinon page `man` (bornée), sinon historique. Affiché `F1-Help`. |
| `F3` (ou `Ctrl+F1`) | Ouvre la page `man` de la commande en cours dans un pop-up (bornée). Affiché `F3-Man`. |
| `PagePréc` / `PageSuiv` | Défilement de l'historique (respectivement vers les entrées plus anciennes / le bas). |
| `F10`      | Aide de Bashop (touches, thèmes, options). Sert aussi de **menu** : `F2` y bascule le mode secret, `F10` rafraîchit. |
| `F2`       | Bascule le **mode secret / capture** on/off (session courante, persistable via `bashop capture`). Affiché `F2-Show Secret` / `F2-Hide Secret`. |
| *clic souris sur `term_stat` (ligne 1)* | Pop-up **ancrée sous le champ cliqué** (descend en ligne 1 car il n'y a pas de place au-dessus), titre « Système — OS / matériel / disques / FS », sections : **OS** (`/etc/os-release` parsé, `uname -sr`, arch) ; **Matériel** (modèle CPU + nb cœurs + fréquence, RAM + swap) ; **Disques et partitions** (`/sys/block` hors loop/ram/zram/dm-, modèle via `device/model`, taille `size`×512, partitions indentées — FreeBSD : `kern.disks` + `diskinfo`) ; **Systèmes de fichiers (/dev)** (`df -hT` parsé en colonnes alignées, sources `/dev/…` uniquement) ; **Montages virtuels** (le reste de `df -hT`). |
| *clic souris sur `term_context`* | Pop-up **ancrée sur le champ cliqué** : champ Net → top 4 **processus** en débit ↓ in / ↑ out **temps réel** (deux échantillons de `ss -H -tunpi` espacés de 300 ms — `bytes_received`/`bytes_sent` lus sur la ligne d'info séparée, sommés par pid ; si aucun trafic sur la fenêtre, repli sur le cumulé par socket ; si `ss` indisponible, repli par interface) ; champ IO → top 4 processus par débit IO disque Ko/s temps réel (delta de `/proc/<pid>/io` sur 300 ms, repli cumulé Ko/Mo/Go si calme) ; champ MEM → pop-up **détail mémoire** (RAM/swap : totale, utilisée, libre, cache, swap) ; champ CPU → pop-up séparée top 4 processus par %CPU (delta de ticks sur 300 ms, repli sur le %CPU cumulé depuis le boot si machine idle — jamais vide) ; ailleurs (dont champ err) → historique des 10 dernières commandes (colonnes `heure | durée | code | commande | message`, erreurs en rouge foncé `#8B0000`). |
| `Alt+Entrée` | Récupère **toute** la suggestion fantôme (le texte gris après le curseur) et laisse le curseur en fin de ligne, **sans valider**. |
| `Ctrl+Entrée` | Récupère le **mot suivant** de la suggestion fantôme, curseur après ce mot, **sans valider** et sans effacer la fin du ghost. |
| `Ctrl+→` | Idem `Ctrl+Entrée` : raccourci de repli pour les terminaux qui ne distinguent pas `Ctrl+Entrée`. |

- **Ghost accepté au clavier** : la suggestion affichée après le curseur peut
  être reprise progressivement, mot à mot (`Ctrl+Entrée` ou `Ctrl+→`) ou d'un
  coup (`Alt+Entrée`). `Ctrl+Entrée` étant ambigu sur les terminaux classiques,
  le **protocole clavier Kitty** (`DISAMBIGUATE_ESCAPE_CODES`) est activé au
  démarrage en *best-effort* (ignoré par les terminaux qui ne le gèrent pas).
  Les terminaux qui ne l'implémentent pas (ex. Konsole ≤ 25.12) envoient `\r`
  pour `Ctrl+Entrée` comme pour `Entrée` : `Ctrl+→` (`CSI 1;5C`, distinct sur
  tous ces terminaux) sert alors de raccourci de repli. `Ctrl+→` n'est
  intercepté que lorsqu'une suggestion est affichée ; sinon il est transmis au
  shell (déplacement mot à mot, comportement readline préservé).

- **Historique défilant** : les lignes évincées de la zone centrale sont
  conservées (10 000 lignes max) et redeviennent consultables par le défilement.
- Au retour au bas de l'affichage (PageSuiv), le curseur réapparaît sur le
  prompt.

Les **pop-ups** (F1, F10) recouvrent la **zone centrale** uniquement : les 3
lignes du cadre (stat, prompt, context) restent visibles.

- **Souris captée en permanence** : au démarrage, Bashop active le suivi
  bouton + glisser + SGR (`DECSET 1000`/`1002`/`1006`, sans `1003`) et gère
  lui-même la souris. Si le programme lancé réclame le suivi souris
  (`1000`/`1002`/`1003`), les évènements lui sont **transmis** (encodage
  `1006`/`1015`) ; sinon Bashop les exploite.
- **Souris fidèle en plein écran** : sous application plein écran, Bashop
  relaie la souris comme tmux. Tant que dure le plein écran et que
  l'application ne capture pas la souris, la **molette** est convertie en
  **flèches** `↑`/`↓` (selon `DECCKM`) au lieu de faire défiler le scrollback ;
  le scrollback et la sélection interne restent suspendus.
- **Molette = scrollback** : la molette fait défiler la zone centrale (historique
  défilant, 10 000 lignes), jamais l'historique du shell — le défilement alterné
  (`DECSET 1007`) est désactivé (rétabli à la sortie, *best-effort*).
- **Sélection et copie internes** : glisser gauche sélectionne (double-clic :
  mot, triple-clic : ligne, avec auto-défilement aux bords) ; le texte est copié
  dans le presse-papier via **OSC 52** ; un retour « copié : N lignes » s'affiche
  dans la ligne de contexte. Le clic-milieu colle le presse-papier système
  (`wl-paste`/`xclip`/`xsel` sous Linux, `pbpaste` sous macOS/FreeBSD,
  `Get-Clipboard` sous Windows) et, à défaut, la dernière copie interne ;
  si rien n'est disponible, une notification « presse-papier vide » s'affiche.
  La sélection native de l'hôte reste accessible en maintenant `Maj`
  (convention kitty/xterm).
- **Écran alterné** : `DECSET 1049` sauvegarde grille et curseur et les
  restaure à la sortie (le scrollback survit à `vim`/`less`).

## 5. Thèmes et prompt

Un thème décrit le **suffixe** affiché et les couleurs. Quatre thèmes fournis :

| Thème      | Suffixe | Couleur / style |
|------------|---------|-----------------|
| `classique`| `  >  ` (champ 6) | vert foncé (base) |
| `wheel`    | `  >>  `        | violet |
| `root`     | ` >>>> `        | rouge, fond rouge foncé (aussi sous `sudo -i` via OSC 1337) |
| `distant`  | `>>~`   | accent cyan `#7FD4E8`, fond bleu nuit `#1B2A3A` |

- Largeur de suffixe **normalisée** : champ de **6 colonnes**, cadré à
  **gauche** (remplissage en fin) pour rapprocher le suffixe du chemin, la
  largeur restant constante pour ne pas décaler le curseur.
- **Bascule automatique** vers `root` si un token `sudo`, `doas`, `su` ou
  `sudoedit` apparaît **n'importe où** dans la ligne — y compris dans une
  **commande composée** (`sudo apt && reboot`, `echo $(sudo x)`…). La détection
  passe par `lexer.rs` (découpage en mots + test de déclencheur), et non par un
  simple `contains` (pour éviter `pseudo`, `ls /sudo`…).
- **Thème initial `auto`** : suit le privilège détecté — `root` si uid 0,
  `wheel` si l'utilisateur appartient au groupe d'administration **de l'OS
  hôte** (`wheel`/`sudo`/`admin`/`adm` sous Linux, `admin`/`wheel` sous macOS,
  `wheel`/`operator` sous FreeBSD, `Administrateurs` sous Windows), sinon
  `classique`. Un nom explicite (`classique`, `wheel`, `root`, `distant`) prime.
- **Thème distant** : une connexion distante détectée par `lexer`
  (`ssh`, `sshpass`→`ssh`, `telnet`, avec `utilisateur@hôte` ou `-l user`)
  bascule le thème vers `distant`. Si l'utilisateur distant est `root`, le thème
  `root` prime. La bascule ne s'applique qu'au thème `auto`/vide — un nom
  explicite reste prioritaire. La zone centrale garde son fond (fixé par l'`OSC
  11` initial) ; seuls `term_stat`, `term_context` et le prompt changent.
- **Badge root** : clignotement via **SGR** (pas de clignotement de l'invite
  entière).

Couleurs par défaut (surchargeables via `~/.opshellrc`) :

| Élément | Couleur | Fond |
|---------|---------|------|
| `term_stat` | F1 `#E6EDF3` gras | B1 `#2E3440` |
| `term_context` | F1 `#E6EDF3` gras | B2 `#2E3440` |
| accent (flèche, suffixe, `user@host`) | F7 `#8AE68F` gras | B1 |
| chemin | F3 `#6EA8FF` | transparent |
| historique | F5 `#A6B0CC` italique | transparent |
| heure | F6 `#7EB0DE` italique | transparent |
| charset | F8 `#FAB387` | transparent |

Ces couleurs de prompt sont volontairement **saturées** pour conserver du
contraste sur fond sombre, y compris après l'éclaircissement `wheel`.

La **personnalisation des couleurs** (via `~/.opshellrc`) ne s'applique qu'aux
zones `term_stat`, `term_context` et au prompt, et seulement pour les thèmes
`classique` et `wheel` :

- `classique` : choix utilisateur rendu **tel quel** ;
- `wheel` : les couleurs du `classique` (personnalisées ou par défaut) sont
  **toujours éclaircies vers le blanc** : **30 %** pour les textes, **20 %**
  seulement pour les **fonds** (`STAT_BG`, `CONTEXT_BG`, `PROMPT_BG`), afin de
  resserrer l'écart de fond avec `classique` ;
- `root` : **figé** — aucune personnalisation n'est appliquée.

Les six clés (`STAT_FG`, `STAT_BG`, `CONTEXT_FG`, `CONTEXT_BG`, `PROMPT_FG`,
`PROMPT_BG`) s'écrivent en `#RRGGBB` et valent par défaut `classique` :
`STAT_FG/CONTEXT_FG` = F1, `STAT_BG/CONTEXT_BG` = B1/B2, `PROMPT_FG` = accent
(vert `#8AE68F`), `PROMPT_BG` = B1. Voir §10 pour le sélecteur.

## 6. Options et aide contextuelle

Dès le **premier espace** saisi, `term_context` propose des options pour la
commande, dans cet ordre de résolution :

1. `--help` (exécution rapide, sortie capturée) ;
2. sinon page `man` ;
3. sinon suggestions issues de l'**historique**.

Contraintes : **cache borné** indexé `(commande, mtime)`, **thread non
bloquant** (le prompt ne gèle jamais), suggestions disponibles hors-ligne.

Dans une commande composée, l'aide (`F1`, `Ctrl+F1`) et les suggestions visent
le **dernier segment** (partie après le dernier séparateur de haut niveau `|`,
`;`, `&&` ou `&`), et non la première commande de la ligne : `find / … | wc` +
`F1` documente `wc`.

## 7. Sécurité

Bashop est un **garde-fou** au-dessus du shell, jamais un empêchement : il
alerte et propose, l'utilisateur décide.

- **Gating de l'Entrée** au prompt : analyse de la ligne avant exécution, suivie
  d'un **overlay de confirmation** si un risque est détecté.
- Détection de **commandes destructrices** (`rm -rf /`, `dd`, `mkfs`, …).
- **Paste safety** : un collage **multi-lignes** ouvre un **overlay de
  confirmation** (aperçu des premières lignes) avant transmission ; le
  *bracketed paste* est respecté (DECSET `2004`) si le programme enfant l'a
  activé. Avertir avant exécution d'un collage suspect.
- Détection de **secrets** dans la ligne.
- Proposition de **`--dry-run` / `-n`** quand c'est applicable : si la commande
  jugée risquée appartient à un programme dont la simulation est stable
  (`rsync`, `make`, `apt`/`apt-get`, `pip`/`pip3`, `npm`, `git clean`),
  l'overlay de confirmation affiche la variante simulée et la touche `d`
  l'exécute (`rsync --dry-run …`, `make -n …`, `apt-get -s …`, …) au lieu de la
  commande brute.
- Signalement de l'**historique dangereux** : toute ligne risquée présente au
  prompt — saisie ou **rappelée** par `↑` — est signalée en continu au centre de
  `term_context` (`⚠ motif…`), avant même de valider ; le gating de l'Entrée
  reste la barrière bloquante.
- ~~Correction « vouliez-vous dire ? » (distance d'édition)~~ : **non retenue**.
  Seule la complétion par préfixe déjà offerte par le ghost-text continu de
  saisie est proposée.

## 8. Mode capture

- **Implémenté** et **actif par défaut**.
- Masque à l'affichage de la zone centrale : **IP, MAC, hostname/FQDN, secrets**
  (remplacements à longueur constante, la mise en page n'est pas décalée).
- Bascule par `F2` (session courante), par le **menu `F10`**, et par la
  sous-commande CLI `bashop capture on|off|toggle` qui **persiste** la valeur
  dans `~/.opshellrc` (`CAPTURE=`).

## 9. Productivité et robustesse

- **Notification de fin de commande longue** : quand une commande dure plus de
  `NOTIFICATION_SEUIL` secondes (défaut 5), son retour au prompt (marqueur
  `OSC 133;A`, garanti bash/zsh) affiche pendant quelques secondes
  `⏱ terminée en N s` au centre de `term_context`. Désactivable par
  `NOTIFICATION=off`.
- **Horodatage optionnel** des commandes : avec `HORODATAGE=on`, le centre de
  `term_context` affiche après la commande :
  - code retour `0` (**vert**) : la **durée d'exécution** seule, `(3 s)` ;
  - code retour `> 0` (**rouge**) : `✗ N [commande]` suivi de l'**heure du
    fail** (`✗ 14:32:52`), heure de réception du code retour (`OSC 133;D`) —
    y compris pour les commandes composées et dans les pipes (avec `pipefail`,
    un échec de segment intermédiaire remonte naturellement en code non nul.
    Sans `pipefail`, seul le code du dernier segment du pipe est connu, comme
    le shell). `commande` est le premier mot du dernier segment de la ligne
    exécutée.
- Mode **dégradé** si le terminal ne supporte pas les capacités requises.
- **Réponses d'émulation** : l'émulateur répond aux requêtes de l'application —
  `DA` (`CSI c` → `CSI ?1;2c`), `DSR` (`CSI 6n` → position du curseur, `CSI 5n`
  → `CSI 0n`) — et les écrit vers l'enfant ; le titre (`OSC 0`/`OSC 2`) et la
  forme du curseur (`CSI q`) sont relayés à l'hôte. Les requêtes de couleur
  (`OSC 4`/`10`/`11`/`12`) ne sont pas relayées à l'hôte.
- **Presse-papier OSC 52 en session imbriquée** (bashop dans `ssh` dans
  bashop) : toute séquence `OSC 52` reçue de l'enfant — copie (`52;c;<b64>`)
  ou demande (`52;c;?`) — est **relayée telle quelle vers l'hôte**, de sorte
  que chaque niveau remonte la copie jusqu'au terminal racine ; la demande est
  en outre répondue localement (presse-papier de la machine courante). À
  l'inverse, une réponse `OSC 52` arrivant sur stdin (clavier) est forwardée
  telle quelle à l'enfant. Les deux sens du copier/coller sont ainsi
  préservés à travers les sessions ssh imbriquées.
- **Rappel de touches** toujours présent dans `term_context`.
- **Restauration terminal** : `SIGTERM`/`SIGINT`/`SIGHUP`/`SIGQUIT` (et le hook
  de panique) rétablissent termios, écran alterné, souris, fond et curseur, puis
  tuent l'enfant ; le redimensionnement (`SIGWINCH`/crossterm) répercute la
  taille sur le PTY.
- **Fournisseurs en cache** : FQDN, IP locale, identité, flavor OS, pays et
  privilège sont résolus **une fois** (`OnceLock`) ; la charge système est lue
  au tick de rafraîchissement (`REFRESH_MS`, défaut 0,5 s — voir §10), jamais à
  chaque rendu.

## 10. Configuration — `~/.opshellrc`

Format **neutre `KEY=VALUE`**, lu et interprété par le binaire Bashop, **jamais
sourcé** par un shell (pas d'exécution de code arbitraire). Les clés inconnues
sont ignorées ; les valeurs par défaut s'appliquent en l'absence de fichier.

Clés reconnues (extrait) :

| Clé | Effet |
|-----|-------|
| `THEME` | Thème de prompt (`classique`, `wheel`, `root`, `distant`). |
| `TRIGGERS` | Tokens déclenchant la bascule root (défaut `sudo doas su sudoedit`). |
| `SUFFIX_WIDTH` | Largeur normalisée du champ suffixe (défaut `6`). |
| `CAPTURE` | Mode capture `on`/`off` (défaut `on`) ; réécrit par `bashop capture`. |
| `NOTIFICATION` | Notification de fin de commande longue `on`/`off` (défaut `on`). |
| `NOTIFICATION_SEUIL` | Durée minimale en secondes (défaut `5`). |
| `HORODATAGE` | Horodatage des commandes `on`/`off` (défaut `off`). |
| `LIGNE_VIDE` | Ligne vide avant chaque nouvelle invite `on`/`off` (défaut `on`). |
| `REFRESH_MS` | Intervalle de rafraîchissement du cadre en **ms** (défaut `500`, borné à `[50, 60000]` ; alias `REFRESH`). |
| `STAT_FG` / `STAT_BG` | Texte/fond de `term_stat` en `#RRGGBB` (vide = thème). |
| `CONTEXT_FG` / `CONTEXT_BG` | Texte/fond de `term_context` en `#RRGGBB` (vide = thème). |
| `PROMPT_FG` / `PROMPT_BG` | Accent/fond du prompt en `#RRGGBB` (vide = thème). |

`LIGNE_VIDE` n'agit que sur le **prompt Bashop** : une ligne vide est imprimée
avant chaque nouvelle invite, **sauf la toute première**, de sorte que le prompt
quitte le bas du cadre après une commande (effet appliqué aux deux shells). 
Les clés couleur sont **sans effet sur `root`** (figé) et rendues éclaircies
sous `wheel` (voir §5).

`bashop config` ouvre l'interface de configuration (formulaire op-tui sur
ratatui : navigation `↑/↓`, édition `Entrée`, annulation `Échap` d'un champ,
`F2` ou `Échap` en liste = **enregistrer et quitter**). Les champs de couleur
affichent un **échantillon réel** et ouvrent un **sélecteur** sur `Entrée` :
grille **8×8** (entrée « défaut » en première case, puis 63 couleurs couvrant
les **extrêmes** — noir `#000000` et blanc `#FFFFFF` purs — et 11 teintes × 5
nuances), navigation aux flèches, `Entrée` valide, `Échap` annule. `--reload-rc`
relit `~/.opshellrc` et affiche le résumé de la configuration active **sans**
ouvrir l'interface (pratique après édition manuelle ou en non-tty). La règle « ne
jamais éditer un fichier déployé à la main » s'applique aussi aux rc.

## 11. Architecture du code

```
src/
  lib.rs         module racine
  main.rs        point d'entrée, dispatch clap
  cli.rs         sous-commandes run|install|uninstall|config|detect|template|prompt|capture (+ _guard/_nested)
  config.rs      lecture ~/.opshellrc (KEY=VALUE) + tests
  config_ui.rs   interface `bashop config` (formulaire op-tui + --reload-rc)
  theme.rs       themes, suffixe, couleurs + tests
  lexer.rs       decoupage, declencheur et session distante (ssh/telnet) + tests
  detect.rs      OS, arch, shell, privilege, anti-nidification
  install.rs     injection/retrait idempotent du bloc dans les rc
  bootstrap.rs   contenu du bloc (rc bash/zsh, OSC 1337, PROMPT_COMMAND)
  observe.rs     observation des frappes (OSC 133 + repli idle)
  restauration.rs restauration terminal (signaux + RAII + hook panique)
  safety.rs      garde-fous (commandes destructrices, secrets)
  providers.rs   fournisseurs de suggestions (~ help, man, historique)
  shells.rs      noms et resolution des shells + tests
  keymap.rs      touches du cadre
  host/
    mod.rs       hote PTY
    pty.rs       allocation (forkpty Unix, ConPTY Windows)
    pump.rs      boucle entree/sortie  (ex-« loop », renomme : mot reserve)
    resize.rs    SIGWINCH / resize ConPTY
  term/
    mod.rs       emulation zone centrale
    parser.rs    parseur VT
    grid.rs      grille N-2 lignes
    overlay.rs   ghost-text, pop-up
  frame/
    mod.rs       cadre
    stat.rs      term_stat
    context.rs   term_context

tests/
  pty.rs         integration par pseudo-terminal (reemulation d'un vrai programme)
```

Dépendances : `op-tui` (**path**, dépôt de primitives TUI dans
`~/projets/Libs/op-tui`, symlink `op-tui -> ../Libs/op-tui`), `clap 4.5`
(derive), `anyhow 1.0`, `serde`, `serde_json`. Profil `release` :
`lto`, `codegen-units = 1`, `strip`, `panic = "abort"`.

## 12. Distribution

- **Binaires pré-compilés** : aucune chaîne de compilation sur la cible
  (indispensable DSM 7.2 / SRM).
- **Installateurs noarch** : `build/install.sh` (Unix, y compris Git Bash/MSYS)
  et `build/install.ps1` (Windows natif) détectent OS/arch, **sélectionnent**
  l'archive correspondante dans l'index (os/arch + variante), vérifient le
  **SHA256**, installent puis lancent `bashop install`. Sur Synology (DSM/SRM),
  la variante statique `musl` est préférée automatiquement ; `VARIANTE` force un
  choix, `VERSION` épingle une version.
- **Index JSON** (`build/index.sh` → `dist/index.json`) : chaque entrée associe
  `os`/`arch`/`version`/**`variante`** à une `url` et un `sha256`. L'index est
  versionné dans le dépôt et les installateurs le lisent par défaut depuis
  `raw.githubusercontent.com/…/master/dist/index.json` (déterministe, sans
  dépendre du redirect `releases/latest` de GitHub) ; il est aussi joint aux
  *releases* comme asset `index.json`.
- **Nomenclature des archives** :
  `bashop-<version>-<os>-<arch>[-<variante>].tar.gz` (Unix) ou
  `bashop-<version>-<os>-<arch>[-<variante>].zip` (Windows) — ex.
  `bashop-1.1.0-linux-x86_64-musl.tar.gz`, `bashop-1.1.0-windows-x86_64.zip`.
- **Cibles** : `linux x86_64` (Ubuntu, glibc), `linux x86_64-musl` (statique,
  DSM), `linux armv7-musl` (`armv7-unknown-linux-musleabi`, **soft-float** :
  routeurs Synology SRM RT1900ac (SRM 1.2) et MR2200ac (SRM 1.3), DSM ARMv7),
  `freebsd x86_64` (compatible CURRENT et STABLE, lié à `libc.so.7`),
  `linux aarch64`, `windows x86_64` (PowerShell complet + `cmd` best-effort).
- **Bootstrap runtime** : `bash`/`zsh`/`sh` (fichiers rc), **PowerShell**
  (profil `$PROFILE.CurrentUserCurrentHost`, dot-source du profil existant puis
  redéfinition de `prompt`, marqueurs `OSC 133;A/B/D` et `1337;Bashop;…`) et
  **`cmd` best-effort** (`AutoRun` `HKCU\…\Command Processor` posant `PROMPT` :
  marqueurs `133;A/B` et couleurs, **sans** marqueur de fin `133;D` — limite
  native de `cmd` ; statut par repli « idle »).
- **Constantes de release** : `src/lib.rs` déclare trois constantes figées à
  la compilation — `BASHOP_VERSION` (`env!("CARGO_PKG_VERSION")`, suit
  `Cargo.toml`), `BASHOP_STATUS` (statut de la release) et `BASHOP_DATE`
  (`jj-mm-yyyy`). `bashop -v` / `-V` / `--version` écrit **deux lignes sur
  stderr** (format skill `opa-structure-projets`) : `bashop : (C) <année> OPA
  Technologies, All right reserved`, puis en **rouge foncé** `\tVersion
  <version> (<statut>) <date> [<os>-<arch>[-musl>]` (le bundle = cible de
  compilation).
- Compilation croisée via `cargo zigbuild` (zig) pour les cibles non natives.
- Compilation locale = option de **développement** uniquement.

## 13. Jalons

| Jalon | Contenu |
|-------|---------|
| **M0** | Squelette du crate, `SPEC.md`, licence, docs, scripts de build. |
| **M1** | Hôte PTY Unix + émulateur VT + intégration `bash`. |
| **M2** | Redimensionnement, plein écran, ghost-text. |
| **M3** | `zsh`, `sh`, PowerShell, `cmd`. |
| **M4** | Sécurité (§7) + configuration (§10). |
| **M5** | Mode capture, session, charge, notifications. |
| **M6** | Distribution (releases, index, installateurs). |
| **M7** | Pane fidèle VT (zones de défilement, alt-screen, réponses DA/DSR) + thème `distant` + tests PTY — **1.1.0**. |

## 14. Conventions de code

- Langue : identifiants cohérents par module (français ou anglais, jamais
  mélangés) ; messages utilisateur et documentation en **français**.
- **Norme d'accolade** : `{` ouvrante sur ligne séparée indentée de 2, contenu
  +4, `}` fermante alignée ; +2 par niveau d'imbrication (voir `AGENTS.md`).
- Tests unitaires inline `#[cfg(test)] mod tests`, noms explicites en français.
- `cargo test` doit passer et `cargo build` rester sans avertissement avant
  tout commit.
