# TASKS.md — LivePaper

Tableau de bord du projet, **lu et mis à jour par l'agent** à chaque session.
Règles d'utilisation : voir la section 7 de [`AGENTS.md`](./AGENTS.md).

**Légende** : `[ ]` à faire · `[~]` en cours · `[x]` terminé · `[!]` bloqué
Ne renumérote jamais les identifiants. Ajoute les nouvelles tâches à la fin de leur priorité.

## État actuel

- **Dernière mise à jour** : 2026-12-14 (P3-00 rouvert : CPU tray intermittent à re-valider ; captures P3-01 restantes)
- **Compile** : `fmt`, `clippy -D warnings`, `build` et 42 tests passent (CI Windows du 14/12 sur la PR #1)
- **Testé sous Windows** : filtre FPS testé avec mpv ; distinction géométrique maximisé/plein écran et migration des réglages testées ; mesures du lot 3 (03/12 au soir) : CPU LivePaper en tray passé de 6,25 % à 0 % après le correctif, confirmé à 21:58, 22:01 et 22:12 en vidéo et 22:07 en image ; comportement UI/mpv des correctifs du 14/12 non vérifié visuellement
- **Fonctionnel** : GUI, CLI, bibliothèque avec recherche/filtres/tri et dossiers surveillés, miniatures asynchrones et cache local, drag & drop, pause / reprise via IPC mpv, comportements configurables pour fenêtres maximisées et plein écran, tray, démarrage Windows, cible d'écran, rotation automatique, réglages mpv, mpv embarqué (Git LFS + copie au build) et installeur WiX
- **Régression connue** : aucune pour P0-01
- **Bug CLI** : P0-05 corrigé (binaire console natif, sortie CLI flushée)

---

## P0 — Bloquant (à traiter en premier)

- [x] **P0-01 — Réparer la régression de l'UI dans `gui.rs`.** Compilation vérifiée ; test visuel sous Windows non effectué.
      Dans `update()`, les boutons de la barre d'actions (Ajouter, Lecture / Pause, Aléatoire, Arrêter, statut) ont été collés **à l'intérieur de la boucle des cartes** et ont remplacé le contenu d'une carte (badge VIDÉO / IMAGE, nom, dossier, boutons Appliquer et Supprimer). Conséquences : plus de moyen d'appliquer ou de supprimer un fond depuis la liste, `action` n'est jamais renseigné, `name`, `folder`, `i`, `badge`, `is_video`, `Action`, `DANGER`, `VIDEO`, `IMAGE` deviennent du code mort.
      À faire : restaurer le contenu d'origine des cartes ; déplacer le bouton **Lecture / Pause / Reprendre** dans la barre d'actions du bas (une seule barre, sans doublon) ; garder le bouton Arrêter désactivé quand rien ne tourne ; zéro warning.
      Critère : chaque carte montre badge, nom, dossier, Appliquer / Actif, Supprimer ; la barre du bas contient Ajouter, Lecture-Pause, Aléatoire, Arrêter et le statut.

- [x] **P0-02 — Fond d'écran perdu en mode CLI.** Implémenté avec PID persistant ; compilation vérifiée, comportement mpv non testé sous Windows.
      Dans `run_cli` (`main.rs`), l'`Engine` est détruit à la fin du bloc et son `Drop` appelle `stop()`, ce qui tue mpv immédiatement : `--set`, `--random` et `--apply-last` ne laissent probablement rien à l'écran. Choisir un modèle (processus mpv détaché qui survit à la CLI, avec PID mémorisé dans un fichier d'état) et l'implémenter. Adapter `--stop` en conséquence (voir P1-01).

- [x] **P0-03 — Unifier le nom du projet.** Titres et documentation renommés LivePaper ; configuration et PID migrés par copie depuis `%APPDATA%\LocalWallpaper`, sans supprimer les originaux.
      Le dépôt s'appelle LivePaper mais `README.md`, le titre de la fenêtre, le titre dans l'UI et le dossier de config (`%APPDATA%\LocalWallpaper`) disent « LocalWallpaper ». Choisir un nom, l'appliquer partout et **migrer** l'ancien dossier de config sans perte.

- [x] **P0-05 — Corriger l'affichage CLI sous Windows.** Le binaire est natif console, les sorties sont flushées et `--list`/`--stop` retournent correctement au terminal. Vérifié dans PowerShell Windows.

- [x] **P0-04 — Réparer `engine.rs` (code dupliqué qui ne compilait pas).** Corrigé dans le commit `3b6a368` : bloc dupliqué supprimé, erreur d'`attach_layered` propagée. _Compilation non revérifiée._

- [x] **P0-06 — Corriger l'erreur de lancement mpv 50 depuis l'interface.** Flux standards de mpv isolés et repli `DETACHED_PROCESS` ajouté pour l'erreur 50 ; le démarrage GUI réel n'a pas reproduit l'erreur et reste à confirmer par l'utilisateur.

- [x] **P0-07 — Remplir l'écran avec les images sans bandes noires.** `--panscan=1` recadre proportionnellement les images fixes ; la fenêtre mpv est dimensionnée à toute la zone bureau dans les deux structures Windows. Fonctionnement visuel confirmé par l'utilisateur.

## P1 — Fiabilité

- [x] **P1-01 — Arrêt ciblé de mpv.** Réalisé avec P0-02 : `--stop` cible uniquement le PID mémorisé par LivePaper ; exécution mpv non testée sous Windows.
- [x] **P1-02 — Erreurs visibles.** Les échecs de sauvegarde sont affichés en GUI et sur stderr en CLI ; les erreurs Engine d'application, vérification et arrêt remontent au statut ou stderr. `fmt`, clippy, build et 4 tests passent ; les échecs d'E/S n'ont pas été provoqués artificiellement.
- [x] **P1-03 — Centraliser les types de médias.** `is_media`, `is_video` et les extensions sont regroupés dans `media.rs`, utilisé par le CLI et l'UI ; `fmt`, clippy, build et les 4 tests existants passent.
- [x] **P1-04 — Tests unitaires.** Tests ciblés sur les défauts/sérialisation/chemins de `Config`, `collect` récursif, `resolve_target` et les types média ; `clippy`, build et 10 tests passent.
- [x] **P1-05 — CI GitHub Actions** (`windows-latest`) : workflow Rust 1.95 pour `fmt`, `clippy -D warnings`, build et test ; commandes validées localement, exécution GitHub à confirmer.
- [x] **P1-06 — Détection de mpv absent ou incompatible** au démarrage : diagnostic, choix de `mpv.exe` et lien officiel ajoutés ; compilation et tests validés, UI non vérifiée visuellement dans cette étape.
- [x] **P1-07 — Robustesse de la pause.** L'état est relu via IPC et les processus terminés sont détectés ; le pipe est propre à chaque Engine, son identifiant est persisté et l'ancien format PID reste pris en charge. IPC mpv vérifiée localement.
- [x] **P1-08 — Config sûre.** Sauvegarde `.bak` avant écriture, config corrompue préservée avec erreur explicite et champs serde manquants par défaut ; tests dédiés passent.
- [x] **P1-09 — Cohérence des versions.** `README.md` et `Cargo.toml` déclarent tous deux Rust 1.95 ou plus récent.
- [x] **P1-10 — Démarrage sans `expect()` sur l'icône de fenêtre.** Le décodage de l'icône retourne un `Result` ; en cas d'échec, l'erreur est affichée et la fenêtre démarre sans icône au lieu de planter. Test de décodage ajouté ; démarrage sans icône non testé visuellement sous Windows.
- [x] **P1-11 — Copie de mpv respectant `CARGO_TARGET_DIR`.** `build.rs` déduit le dossier de sortie depuis `OUT_DIR` au lieu d'un chemin `target/<profil>` codé en dur, ce qui permet de builder avec les artefacts hors du dossier du dépôt (utile si `target` sous `Documents` est perturbé par la synchronisation ou l'antivirus : échecs locaux `os error 3` du 14/12, CI verte sur le même code).

## P2 — Fonctionnalités et UX

- [x] **P2-01 — Miniatures** d'images et première frame vidéo générées en arrière-plan, avec cache disque indexé par le chemin et les métadonnées ; 18 tests et contrôles Rust passent, UI non vérifiée visuellement.
- [x] **P2-02 — Icône de zone de notification** : commandes, réouverture et fermeture complète de l'application confirmées par l'utilisateur ; 21 tests et contrôles Rust passent.
- [x] **P2-03 — Démarrage automatique avec Windows** : case à cocher dans l'interface, entrée HKCU Run lançant `--apply-last` avec le chemin cité ; bascule du registre testée, UI non vérifiée visuellement.
- [x] **P2-04 — Multi-écrans** : choix d'un écran ou de tous, géométrie virtuelle testée ; multi-écran réel non vérifié (un seul écran disponible).
- [x] **P2-05 — Rotation automatique** : défilement séquentiel réglable de 1 à 1 440 minutes, suspendu en pause et actif fenêtre masquée ; logique testée, cycle GUI/mpv non vérifié visuellement.
- [x] **P2-06 — Panneau de réglages** : audio / volume, mode d'ajustement, limite FPS 10–120, chemin de mpv et décodage matériel ; 32 tests, contrôles Rust et filtre testé avec mpv, UI non vérifiée visuellement.
- [x] **P2-07 — Pause intelligente** : détection séparée des fenêtres maximisées et du vrai plein écran ; comportements ajustables dans les réglages (P2-12).
- [x] **P2-08 — Recherche, filtre et tri** par nom/chemin et type de média ; scan récursif des dossiers surveillés en arrière-plan toutes les 30 secondes ; 37 tests et contrôles Rust passent, UI non vérifiée visuellement.
- [x] **P2-09 — Ajout de dossiers depuis l'UI** : import récursif non bloquant et gestion de la liste des dossiers surveillés ; 37 tests et contrôles Rust passent, UI non vérifiée visuellement.
- [x] **P2-10 — Confirmation / annulation** : retrait de la bibliothèque après confirmation ; fichier source conservé ; 37 tests et contrôles Rust passent, UI non vérifiée visuellement.
- [x] **P2-11 — Raccourcis clavier** : ajout de médias, pause/reprise, aléatoire, arrêt, application de la sélection et focus recherche ; désactivés pendant la saisie de texte ; 37 tests et contrôles Rust passent, UI non vérifiée visuellement.
- [x] **P2-12 — Comportement des fenêtres** : réglage indépendant pour le plein écran et la maximisation (continuer, arrêter ou mettre en pause) ; rétrocompatibilité de l'ancien réglage, `fmt`, clippy, build et 39 tests passent, UI/mpv non vérifiés visuellement.

## P3 — Finition

- [~] **P3-00 — Optimisation** : cache de 96 textures, réveils UI événementiels, miniatures libérées en tray, lectures IPC mpv évitées quand la pause intelligente est déjà active et chemin du fond cloné seulement en cas de changement. Validé par le lot 3 de mesures : tray vidéo 6,24–6,25 % CPU jusqu'à 21:55, puis 0 % à 21:58, 22:01 et 22:12 ; tray image 0 % à 22:07 ; fenêtre ouverte 0–0,01 %. RAM LivePaper ~98–106 Mio, VRAM mpv ~562 Mio en vidéo (côté mpv, inchangée). Re-vérification du 14/12 sur la branche de la PR #1 : motif intermittent et indépendant du média (13:35 vidéo 0 %, 13:36 image 6,23 %, 13:51 vidéo 6,25 %, 13:51 image 0 %). Diagnostic en cours : le 14/12 à 14:07, un seul thread sature un cœur en tray vidéo (10,02 s CPU sur 10 s, état Running, série d'échantillons plate à 6,13–6,31 %) pendant que tous les autres threads dorment ; en image, 0 %. L'adresse de démarrage des threads ressort à 0 via `Get-Process`, donc attribution par compteurs temporaires : `LIVEPAPER_DIAG=1` fait écrire toutes les 5 s les deltas par sous-système (appels `update()`, retours anticipés, repaints demandés, réveils par source, miniatures décodées, itérations comportements, commandes IPC, scans de dossiers) dans `diag.log` à côté de la configuration. Instrumentation à retirer avant merge ; aucun correctif spéculatif avant attribution (un durcissement du worker de miniatures essayé le 14/12 a été retiré pour cette raison).
- [ ] **P3-01 — README à jour** : README réécrit (fonctionnalités, compilation, installeur MSI, mpv embarqué, CLI, configuration, dépannage, mesures) et fichier `LICENSE` MIT ajouté ; la mention « native-windows-gui » avait déjà disparu. Reste : captures d'écran à prendre sous Windows (bibliothèque, réglages mpv, menu de zone de notification).
- [x] **P3-02 — `Structure.md` et `.gitignore`** : arbre régénéré sans chemin personnel, `.gitignore` corrigé (coquille `.vscoder`, journaux et artefacts ignorés) et `install.log` retiré du dépôt.
- [x] **P3-03 — Icône d'application** : icône de l'exécutable via `winres` (`build.rs`, métadonnées ProductName / FileDescription / OriginalFilename), icône de fenêtre et de zone de notification depuis `assets/icon.png`. Affichage sous Windows non revérifié dans la session du 14/12.
- [ ] **P3-04 — Releases GitHub** : archive portable ou installeur. L'installeur WiX et le mpv embarqué existent déjà (`wix/main.wxs`, `vendor/mpv.exe` en Git LFS) ; il reste le workflow de release et la première publication.
- [ ] **P3-05 — Internationalisation** (français par défaut, anglais en option).

---

## Notes techniques à conserver

- mpv est lancé avec `--wid=<HWND Progman ou WorkerW>`, `--no-config` et un named pipe IPC propre à chaque `Engine` (`livepaper-mpv-<pid>-<compteur>`), persisté avec le PID dans `livepaper.pid` pour les lancements CLI détachés.
- Le contrôle (pause) passe par ce named pipe ; un seul fond actif à la fois, mais chaque instance a son canal.
- `mpv.net` est volontairement refusé : utiliser le mpv officiel.
- Windows 11 24H2+ : les icônes restent sous Progman (`SHELLDLL_DefView`), mpv est placé juste derrière.

## Journal (le plus récent en premier)

- **2026-12-14** — P3-00, première capture `diag.log` (14:21) : pendant le spin (9,98 s CPU sur 10 s juste après), tous les compteurs restent plats (`update` 0–273 par 5 s, `early` 0, `behav_iters` 5, `ipc` 0–2, `thumb_jobs` 0) et surtout `ui_hidden=false`, `window_hidden=false`, `hide_pending=false` sur toutes les lignes : la fenêtre n'est jamais passée par le masquage tray (croix) pendant cette capture. Le CPU est donc consommé hors `update()` et hors workers LivePaper — thread principal dans la pompe d'événements/présentation winit-eframe ou thread interne, avec la minimisation (non gérée dans `gui.rs`, seul `close_requested` déclenche le masquage) comme suspect principal. Capture v2 attendue pour trancher (nom du thread + état Win32 de la fenêtre).
- **2026-12-14** — P3-00, `diag-threads.ps1` v2 : nom du thread chaud via `GetThreadDescription` (workers Rust nommés), état Win32 réel des fenêtres (masquée vs minimisée), contexte de configuration, série d'échantillons, queue de `diag.log`, JSON complet et option `-WaitForSymptom` pour attendre le symptôme intermittent. Le même processus passe de spin (vidéo) à 0 % (image) entre deux cycles de masquage : l'état laissé par un cycle de masquage est le suspect principal, devant le média. Script non exécutable depuis la VM de diagnostic (pas de PowerShell Windows) : syntaxe relue, repli adresse+module si les noms reviennent vides.
- **2026-12-14** — P3-00, diagnostic par thread (14:07–14:09) : en tray vidéo, un unique thread (22220) consomme 10,02 s CPU sur 10 s (Running, série plate 6,13–6,31 % sur 20 échantillons, donc boucle et non file de travail qui se vide) ; en tray image, processus à 0 s CPU. `StartAddress` ressort à 0 via `Get-Process` : `diag-threads.ps1` lit désormais aussi `Win32_Thread`, et une instrumentation temporaire `LIVEPAPER_DIAG=1` (compteurs par sous-système journalisés toutes les 5 s dans `diag.log`) est ajoutée pour attribuer le thread chaud à un mécanisme. À retirer avant merge.
- **2026-12-14** — P3-00 rouvert : deuxième série de mesures tray de Mathieux (13:51) inversée par rapport à la première (vidéo 6,25 % CPU app, image 0 %), donc motif intermittent indépendant du média, incompatible avec un bug propre à l'image. À la demande de Mathieux (« trouver d'où vient le CPU core utilisé par le tray avant de faire des modifs au pif »), le durcissement du worker de miniatures essayé dans la foulée (pause en tray + déduplication) est retiré : attribution d'abord. Rappel du mécanisme du 03/12 : le thread main consommait 5 s CPU sur 5 s en tray ; le correctif avait supprimé le repaint différé de 100 ms tant que des miniatures chargeaient, le repaint d'échéance de rotation à chaque frame et les réveils UI non gardés. Diagnostic préparé : `Tools/diag-threads.ps1` (CPU par thread pendant le symptôme) et lecture des séries d'échantillons des JSON de mesures (plate = boucle, décroissante = file de travail).
- **2026-12-14** — Mesures tray de Mathieux sur la branche de la PR #1 : vidéo 0 % CPU app (13:35, mpv 0,52 % CPU / GPU 44,55 % / décodage 17,05 %), image 6,23 % CPU app (13:36, mpv 0,01 %). L'écart image contredit le lot 3 (0 % à 22:07 le 03/12) ; hypothèse principale : génération de miniatures images encore en cours pendant les 10 s de mesure (le worker décode les images dans le processus LivePaper, alors que les miniatures vidéo passent par un sous-processus mpv). Re-mesure image à froid (sans rouvrir la fenêtre, puis 30 s si besoin) restante pour trancher entre transitoire et boucle permanente.
- **2026-12-14** — Session finition P3 (branche `p3-finition-2026-12-14`) : réconciliation de `TASKS.md` avec le code (le lot 3 de mesures du 03/12 au soir valide le correctif tray : 0 % CPU en tray vidéo dès 21:58 et image à 22:07, contre 6,25 % avant) ; P3-00 clos avec deux micro-optimisations (`28ead21` : pas de lecture IPC quand la pause intelligente est déjà active, chemin du fond cloné seulement en cas de changement) ; P1-10 ajouté et corrigé (`2e07102` : plus d'`expect()` sur l'icône de fenêtre, démarrage sans icône en cas d'échec) ; P3-01 README réécrit et `LICENSE` MIT ajouté (`fc39ac0`), captures d'écran restantes ; P3-02 clos (`c1a7994` : `Structure.md` sans chemin personnel, `.gitignore` corrigé, `install.log` retiré) ; P3-03 constaté fait (icône `winres` + fenêtre + tray) ; P3-04 précisé (installeur WiX présent, workflow de release restant). `cargo fmt`, `cargo check` et `clippy -D warnings` (cible Windows) vérifiés localement, puis CI Windows verte sur la PR #1 (fmt, clippy, build et 42 tests) ; UI non vérifiée visuellement, tests Windows de Mathieux restants (voir checklist de la PR).
- **2026-12-03** — P3-00, mesures 1/2 comparées : le lot 2 montre 6,25 % CPU LivePaper en tray pour vidéo et image, 0 % fenêtre ouverte ; le thread `main` consomme 5 s CPU sur 5 s. En vidéo, LivePaper varie de 0,07 Mio de RAM et garde 15,9 Mio de VRAM ; mpv conserve ~562 Mio de VRAM (sa RAM augmente de 8,6 Mio dans le premier essai). Suppression des repaint différés, réveils événementiels, fermeture du viewport différée d'une frame et cache de miniatures vidé au masquage ; `fmt`, clippy, build et 40 tests passent, mesure après redémarrage restant nécessaire.
- **2026-12-03** — P3-00 : analyse des huit relevés (2 par scénario) : LivePaper atteint 6,24 % CPU en tray vidéo contre 0,01 % fenêtre ouverte ; mpv reste comparable (0,23 % contre 0,55 %), RAM/GPU/VRAM stables. Suppression du repaint UI toutes les 250 ms quand masquée ; `fmt`, clippy, build et 40 tests passent, mesures après changement et profilage complémentaire restent à faire.
- **2026-12-03** — P3-00, vidéo avec fenêtre ouverte (10 s) : LivePaper 0 % CPU / 105 Mio WS ; mpv 0,49 % CPU / 302 Mio WS moyen (353 Mio pic), GPU 3D 21,3 %, VideoDecode 17 %, mémoire GPU dédiée 562 Mio et partagée 146 Mio ; mesures image et tray en attente.
- **2026-12-03** — P3-00 en cours : cache de miniatures borné à 96 textures, filtrage sans copie de chemins ni allocations d'extensions, et sondages de fenêtres/copies de bibliothèque évités sans comportement actif ; `fmt`, clippy, build et 40 tests passent, mesures runtime CPU/RAM/GPU restant à faire.
- **2026-12-03** — P2-12 terminé : réglage indépendant du comportement pour les applications en plein écran et maximisées, avec Continuer / Arrêter / Mettre en pause ; ancien réglage conservé à la lecture, `fmt`, clippy, build et 39 tests passent, UI/mpv non vérifiés visuellement.
- **2026-12-03** — P2-07 ajusté : détection séparée des fenêtres maximisées et du vrai plein écran ; pause sur maximisation, arrêt puis réapplication à la sortie du plein écran ; `fmt`, clippy, build et 38 tests passent, réaction mpv réelle non vérifiée visuellement.
- **2026-12-03** — P2-11 terminé : raccourcis Ctrl+O, Ctrl+Maj+O, Ctrl+Espace, Ctrl+R, Ctrl+S, Ctrl+Entrée et Ctrl+F ; les actions ne capturent pas la saisie texte ; `fmt`, clippy, build et 37 tests passent, UI non vérifiée visuellement.
- **2026-12-03** — P2-10 terminé : dialogue de confirmation/annulation avant le retrait d'un fond, sans suppression du fichier source ; `fmt`, clippy, build et 37 tests passent, UI non vérifiée visuellement.
- **2026-12-03** — P2-08/P2-09 terminés : recherche, filtres, tri, ajout récursif de dossiers surveillés et rafraîchissement asynchrone ; `fmt`, clippy, build et 37 tests passent, UI non vérifiée visuellement.
- **2026-12-03** — P2-07 terminé : détection Win32 d'une fenêtre couvrant un écran, pause/reprise via IPC sans écraser une pause manuelle ; `fmt`, clippy, build et 34 tests passent, cycle mpv réel non vérifié visuellement.
- **2026-12-03** — P2-06 terminé : panneau audio/volume, cadrage, limite FPS, mpv et décodage matériel propagé à la GUI, au tray et à la CLI ; `fmt`, clippy, build, 32 tests et lecture mpv avec filtre FPS passent, UI non vérifiée visuellement.
- **2026-12-03** — P2-05 terminé : rotation séquentielle configurable, persistée et active en arrière-plan dans le tray ; `fmt`, clippy, build et 28 tests passent, cycle GUI/mpv réel non vérifié.
- **2026-12-03** — P2-04 terminé : sélecteur d'écran/tous les écrans propagé à GUI, CLI et tray, préférence persistée ; `fmt`, clippy, build et 26 tests passent, géométrie multi-écran réelle non vérifiée (un seul écran disponible).
- **2026-12-03** — P2-03 terminé : case à cocher pour l'entrée HKCU Run vers `--apply-last`, commande préservant les chemins Unicode/espaces ; test de bascule registre isolé, `fmt`, clippy, build et 23 tests passent, UI non vérifiée visuellement.
- **2026-12-03** — P2-02 terminé : fenêtre ciblée par PID et titre, réveillée sans activation, puis fermeture egui ; l'utilisateur confirme que le processus et le tray se ferment, `fmt`, clippy, build, 21 tests et Release passent.
- **2026-12-03** — P2-02 corrigé : commandes tray indépendantes de l'UI cachée, réouverture Win32 et clic gauche/double-clic ; `fmt`, clippy, build, 21 tests et release passent, interactions tray non testées sous Windows.
- **2026-12-03** — P2-02 repris après confirmation que le processus reste actif mais ignore les clics : commandes déplacées dans un worker avec accès moteur partagé, réouverture via Win32 et clic gauche ajoutés ; tests Rust passent, essai UI en attente.
- **2026-12-03** — P2-02 terminé : ajout du menu tray et de la fermeture en mode masqué ; `fmt`, clippy, build et 20 tests passent, test visuel Windows restant.
- **2026-12-03** — P2-01 terminé : miniatures asynchrones avec cache local, décodage direct des images et extraction mpv de la première frame vidéo ; `fmt`, clippy, build et 18 tests passent, extraction mpv vérifiée sous Windows, affichage GUI non vérifié visuellement.
- **2026-12-03** — P1-09 terminé : vérification de la cohérence Rust 1.95 entre `Cargo.toml` et `README.md` ; la documentation était déjà à jour.
- **2026-12-03** — P1-08 terminé : sauvegarde `.bak`, préservation et signalement des configs corrompues, valeurs serde par défaut ; 15 tests, clippy et build passent.
- **2026-12-03** — P1-07 terminé : pause synchronisée avec `get_property`, réponses IPC corrélées malgré les événements mpv, processus détachés vérifiés et pipes uniques ; protocole vérifié contre mpv local, 13 tests passent.
- **2026-12-03** — P1-06 terminé : diagnostic mpv au démarrage, bouton de sélection et lien officiel ; `fmt`, clippy, build et 11 tests passent, sélecteur GUI non vérifié visuellement.
- **2026-12-03** — P1-05 terminé : workflow GitHub Actions Windows avec Rust 1.95 et les contrôles requis ; exécution CI distante en attente.
- **2026-12-03** — P1-04 terminé : ajout de tests Config, chemins mpv, collecte récursive, résolution de cible et types média ; 10 tests passent avec clippy et build.
- **2026-12-03** — P1-03 terminé : centralisation des extensions et de `is_media` / `is_video` dans `media.rs`; `fmt`, clippy, build et 4 tests passent.
- **2026-12-03** — P1-02 terminé : erreurs de sauvegarde config et opérations Engine remontées au statut GUI ou stderr CLI ; `fmt`, clippy, build et 4 tests passent. Les scénarios d'échec d'E/S ne sont pas simulés.
- **2026-12-03** — P0-07 complété après retour utilisateur : la fenêtre mpv est ajustée à la zone cliente du bureau sur WorkerW classique et Progman/SHELLDLL ; `fmt`, clippy, build, 4 tests et release passent. Visuel non vérifié dans cette session.
- **2026-12-03** — P0-07 : ajout de `--panscan=1` uniquement pour les images fixes afin de remplir l'écran sans les déformer ; vidéos inchangées. Tests ciblés, mpv image et release passent ; l'affichage visuel final reste à confirmer.
- **2026-12-03** — P0-06 : après confirmation que seul le lancement GUI échoue, les flux de mpv sont redirigés vers `NUL` et le code retente en `DETACHED_PROCESS` sur erreur Windows 50 ; les deux modes ont été testés sur Windows, mais le clic Play complet n'a pas reproduit le problème. `fmt`, `clippy`, build, tests et build release passent.
- **2026-12-03** — P0-03 corrigé : identité LivePaper unifiée dans l'UI et le README ; configuration et PID copiés vers `%APPDATA%\LivePaper` sans supprimer les anciens fichiers ; tests de migration, `fmt`, `clippy -D warnings`, `build` et `test` passent. P1-01 est aussi satisfait par le ciblage PID de P0-02. Prochaine tâche : P1-02.
- **2026-12-03** — P0-05 corrigé : suppression du sous-système GUI Windows pour garder une console CLI fiable, flush explicite de stdout/stderr et libération de la console pour l'interface GUI ; `--list` et `--stop` vérifiés dans PowerShell Windows.
- **2026-12-03** — P0-02 corrigé : les lancements CLI détachent mpv, mémorisent son PID dans `livepaper.pid` et `--stop` termine uniquement ce PID ; erreurs de configuration visibles. `cargo fmt`, `clippy -D warnings`, `build` et `test` passent. Runtime mpv non testé sous Windows.
- **2026-12-03** — P0-01 corrigé : contenu restauré dans chaque carte, barres d'actions séparées, Arrêter désactivé hors lecture ; `cargo fmt`, `clippy -D warnings`, `build` et `test` passent. UI non vérifiée visuellement sous Windows. Prochaine tâche : P0-02.
- **2026-12-03** — Analyse du commit `3b6a368` : `engine.rs` réparé (P0-04) et pause / reprise via IPC ajoutée. Régression d'UI détectée dans `gui.rs` (P0-01). Rust minimum passé à 1.95 (P1-09). Non compilé, non testé sous Windows. Prochaine tâche : P0-01.
