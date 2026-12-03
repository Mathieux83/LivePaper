# AGENTS.md — LivePaper

Directives pour tout agent IA (Claude Code, Codex, Cursor, Copilot, etc.) qui travaille sur ce dépôt.
Lis ce fichier en entier avant de modifier quoi que ce soit.

## 1. Le projet en bref

**LivePaper** est un fond d'écran animé (vidéo / image / GIF) **local** pour **Windows**.
Il pilote `mpv.exe` en l'incrustant comme fenêtre enfant du bureau (Progman / WorkerW), avec une interface graphique `egui` et une CLI `clap`.

- Langage : Rust, édition 2024, `rust-version = 1.85`
- UI : `eframe` / `egui` 0.32 + `rfd` (sélecteur de fichiers)
- CLI : `clap` 4 (derive)
- Win32 : `winapi` 0.3 (`winuser`, `wincon`, `processenv`, `winbase`)
- Config : `serde` + `serde_json`, fichier JSON dans `%APPDATA%`
- Plateforme cible : **Windows 10 / 11 uniquement** (y compris la structure Progman de Windows 11 24H2+)
- Langue de l'interface et des messages utilisateur : **français**

### Architecture

| Fichier | Rôle |
|---|---|
| `src/main.rs` | Point d'entrée, parsing CLI, bascule CLI / GUI, attachement à la console parente |
| `src/gui.rs` | Interface egui : thème, liste de la bibliothèque, boutons Ajouter / Aléatoire / Arrêter, drag & drop |
| `src/engine.rs` | `Engine` : lance et arrête le processus `mpv` |
| `src/workerw.rs` | Détection de la fenêtre bureau (Progman / WorkerW) et attachement de la fenêtre mpv |
| `src/config.rs` | `Config` (bibliothèque, fond sélectionné, chemin de mpv), chargement / sauvegarde |

Flux principal : `Config::load` → `Engine::apply(media, mpv)` → `workerw::find_target` → spawn de `mpv --wid=<hwnd>` → `workerw::attach_layered`.

## 2. Règle n°1 : le projet doit compiler

**Avant toute nouvelle fonctionnalité, vérifie que `cargo build` passe.**

À la dernière lecture du dépôt, `src/engine.rs` ne compile très probablement pas : `Engine::apply` contient un bloc `Command::new(mpv)...spawn()` dupliqué, un appel `crate::workerw::attach_layered(&target)` sans point-virgule ni gestion du résultat, et une référence à une variable `workerw` qui n'existe pas (reste d'un merge ou d'un copier-coller). C'est la **priorité absolue** (voir section 6).

Commandes de contrôle obligatoires avant de considérer une tâche terminée :

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo build
cargo test
```

Si tu ne peux pas exécuter ces commandes (pas de toolchain Rust, pas de Windows), **dis-le explicitement** à l'utilisateur et ne prétends jamais qu'un code compile ou fonctionne sans l'avoir vérifié. Le code Win32 et mpv ne peut être testé réellement que sous Windows.

## 3. Conventions de code

### Rust
- Code idiomatique, `cargo fmt` sans exception, zéro warning clippy.
- Pas de `unwrap()` / `expect()` en dehors des tests ; propage les erreurs avec `Result`.
- Ne jette pas silencieusement les erreurs (`let _ = cfg.save();` est à remplacer progressivement par une remontée d'erreur visible dans l'UI ou la CLI).
- Tout bloc `unsafe` doit être **minimal**, isolé dans `workerw.rs` (ou un module Win32 dédié) et accompagné d'un commentaire `// SAFETY:` expliquant pourquoi il est sûr.
- Pas de duplication : la liste des extensions médias et `is_media` / `is_video` existent aujourd'hui à plusieurs endroits (`main.rs`, `gui.rs`). Centralise-les dans un seul module (ex. `media.rs`).
- Garde le code Win32 derrière `#[cfg(windows)]` quand c'est pertinent.
- Commentaires de code et noms d'identifiants en anglais ou en français, mais **cohérents** dans un même fichier. Messages affichés à l'utilisateur : toujours en français, accents corrects.

### Dépendances
- N'ajoute une dépendance que si elle apporte un vrai gain. Justifie-la dans le message de commit.
- Le profil `release` est optimisé pour la taille (`opt-level = "z"`, LTO, `strip`, `panic = "abort"`). Ne le change pas sans raison mesurée.
- Mets à jour `Cargo.lock` avec le code (ne l'ignore pas : c'est un binaire).

### Git
- Commits petits, atomiques, au format `type: description` (`fix:`, `feat:`, `refactor:`, `docs:`, `chore:`), en français ou en anglais mais de façon cohérente.
- Ne commit jamais `target/`, de binaires mpv, de médias de test volumineux ni de fichiers de config personnels.

## 4. Directives UI / UX

L'interface actuelle est un thème sombre (fond `#111118`, cartes `#1C1C28`, accent indigo `#6366F1`, badges bleu ciel pour vidéo et vert pour image). **Conserve cette identité visuelle** et améliore-la au lieu de la remplacer.

À respecter :
- **Cohérence des couleurs** : toutes les couleurs passent par les constantes en tête de `gui.rs` (ou un module `theme.rs`). Pas de couleurs en dur dispersées.
- **Retour utilisateur** : chaque action (ajout, application, suppression, erreur) produit un message de statut clair. Les erreurs sont visibles et compréhensibles, jamais silencieuses.
- **Pas de blocage de l'UI** : toute opération longue (scan de dossier, génération de miniatures, lancement de mpv, attente de la fenêtre) doit se faire hors du thread UI, avec un indicateur de progression.
- **Redimensionnement** : l'UI reste utilisable de 580×380 à plein écran.
- **Accessibilité** : contraste suffisant, tailles de texte lisibles, actions principales atteignables au clavier.
- **Boutons destructifs** (Supprimer) : prévoir une confirmation ou une annulation possible (« Annuler » dans la barre de statut).
- Termes cohérents en français : « fond », « bibliothèque », « appliquer », « arrêter ». Ne mélange pas avec de l'anglais dans l'UI.

## 5. Directives de fonctionnement (robustesse)

- **Le fond d'écran ne doit jamais faire planter ni figer le bureau.** Toute erreur Win32 ou mpv est rattrapée et reportée à l'utilisateur.
- **Nettoyage des processus** : `mpv` ne doit jamais rester orphelin. Gère proprement l'arrêt (fermeture de la fenêtre, `--stop`, crash).
- **Ne tue pas les mpv de l'utilisateur** : `stop_running()` exécute aujourd'hui `taskkill /F /IM mpv.exe`, ce qui ferme *tous* les lecteurs mpv de la machine. Préfère mémoriser le PID du processus lancé par LivePaper (dans un fichier d'état) et ne tuer que celui-là.
- **Chemins** : toujours `PathBuf` / `Path`, jamais de concaténation de chaînes. Gère les chemins avec espaces et caractères Unicode.
- **Compatibilité Windows** : toute modification de `workerw.rs` doit rester compatible avec les deux structures du bureau (Windows 10 / 11 < 24H2 avec WorkerW de premier niveau, Windows 11 24H2+ avec `SHELLDLL_DefView` sous Progman). Documente en commentaire ce qui a été testé et sur quelle version de Windows.
- **Config** : `config.json` doit rester rétro-compatible. Tout nouveau champ utilise `#[serde(default)]`. Une config corrompue ne doit pas écraser silencieusement l'ancienne (sauvegarde `.bak` avant d'écrire).
- **Performances** : un fond animé tourne en permanence, donc économise le CPU / GPU (décodage matériel `--hwdec=auto-safe`, pause quand une application plein écran est au premier plan, option pour limiter les FPS).
- **Sécurité** : ne construis jamais de commande shell à partir d'une entrée utilisateur. Passe les arguments à `Command::arg` séparément (comme aujourd'hui).

## 6. Feuille de route priorisée

Traite les points **dans l'ordre**. Une tâche = une branche / un commit propre.

### P0 — Bloquant
1. **Réparer `engine.rs`** : supprimer le bloc dupliqué, corriger `attach_layered(&target)` (point-virgule + propagation de l'erreur avec `?`), supprimer la référence à `workerw` inexistant, vérifier que `cargo build` passe.
2. **Vérifier la durée de vie du processus mpv en mode CLI** : dans `run_cli`, l'`Engine` est détruit à la fin du bloc et son `Drop` appelle `stop()`, ce qui tue mpv aussitôt. `--set`, `--random` et `--apply-last` risquent donc de ne rien laisser à l'écran. Décide d'un modèle clair (processus détaché qui survit à la CLI, ou petit démon) et implémente-le.
3. **Unifier le nom du projet** : le dépôt s'appelle LivePaper, mais le README, le titre de la fenêtre, le titre dans l'UI et le dossier de config utilisent « LocalWallpaper ». Choisis un nom, applique-le partout, et migre l'ancien dossier `%APPDATA%\LocalWallpaper` vers le nouveau sans perte de données.

### P1 — Fiabilité
4. Remplacer `taskkill /IM mpv.exe` par un arrêt ciblé du processus lancé par LivePaper (PID persistant).
5. Gestion d'erreurs visible : plus de `let _ =` sur `save()`, messages d'erreur détaillés dans l'UI.
6. Centraliser `EXTENSIONS`, `is_media`, `is_video` dans un module unique.
7. Ajouter des **tests unitaires** : `Config` (sérialisation, valeurs par défaut, chemin mpv relatif / absolu), `collect` / `walkdir`, `resolve_target`, `is_media`. Isoler la logique pure du code Win32 pour la rendre testable.
8. Ajouter un **CI GitHub Actions** (`windows-latest`) : `fmt`, `clippy`, `build`, `test`.
9. Détecter l'absence de `mpv.exe` au démarrage et guider l'utilisateur (message clair, bouton « Choisir mpv.exe », lien de téléchargement).

### P2 — Fonctionnalités et UX
10. **Miniatures** des médias dans la bibliothèque (image directe, première frame pour les vidéos), chargées de façon asynchrone et mises en cache.
11. **Icône dans la zone de notification** (tray) : appliquer / arrêter / aléatoire sans ouvrir la fenêtre, fermer la fenêtre sans tuer le fond.
12. **Démarrage automatique avec Windows** (option activable) qui exécute l'équivalent de `--apply-last`.
13. **Multi-écrans** : choix de l'écran cible ou même fond sur tous.
14. **Rotation automatique** : changement de fond à intervalle configurable, ou à la connexion.
15. **Réglages** accessibles dans l'UI : audio on/off et volume, mode d'ajustement (remplir / ajuster / étirer), limite de FPS, chemin de mpv, `hwdec`.
16. **Pause intelligente** : suspendre la lecture quand une application plein écran ou un jeu est au premier plan, ou sur batterie.
17. **Recherche / filtre / tri** dans la bibliothèque, et dossiers surveillés (ajout automatique des nouveaux fichiers).
18. Ajout de dossiers depuis l'UI (aujourd'hui seule la CLI accepte un dossier).

### P3 — Finition
19. Mise à jour du **README** (nom, captures d'écran, installation de mpv, exemples CLI, dépannage) et suppression ou régénération de `Structure.md` (il contient un chemin local personnel).
20. Icône d'application et métadonnées de l'exécutable Windows (via `winres` / `embed-resource`).
21. Installeur ou archive portable livrée par les releases GitHub.
22. Internationalisation (français par défaut, anglais en option).

## 7. Méthode de travail attendue de l'agent

1. **Lis** les fichiers concernés avant de les modifier ; ne suppose pas leur contenu.
2. **Planifie** brièvement (3 à 6 lignes) avant les changements non triviaux.
3. **Modifie peu à la fois** : un sujet par commit, pas de refactoring massif mélangé à une fonctionnalité.
4. **Vérifie** avec les commandes de la section 2. Rapporte honnêtement ce qui a été testé et ce qui ne l'a pas été.
5. **Documente** : mets à jour le README et ce fichier quand le comportement, la CLI ou l'architecture changent.
6. **Demande** avant toute décision structurante (changer de bibliothèque UI, changer le moteur de lecture, casser le format de config, ajouter une dépendance lourde).
7. **Ne supprime pas** de fonctionnalités existantes (CLI, drag & drop, thème) sans accord explicite.

## 8. À ne pas faire

- Ne pas porter le projet vers une autre plateforme sans demande explicite (le cœur du projet est Win32).
- Ne pas remplacer `mpv` par un autre moteur sans discussion préalable.
- Ne pas introduire de télémétrie, de connexion réseau automatique ni de téléchargement silencieux.
- Ne pas committer de secrets, de chemins personnels ni de binaires.
- Ne pas laisser de code mort, de blocs dupliqués ou de `TODO` sans explication.

## 9. Définition de « terminé »

Une tâche est terminée quand :
- [ ] le code compile (`cargo build`) sans warning ;
- [ ] `cargo fmt` et `cargo clippy -D warnings` passent ;
- [ ] les tests existants passent et les nouveaux comportements sont testés quand c'est possible ;
- [ ] le comportement a été vérifié sous Windows, ou la limite de vérification est indiquée clairement ;
- [ ] le README / AGENTS.md sont à jour si nécessaire ;
- [ ] le message de commit décrit le pourquoi, pas seulement le quoi.
