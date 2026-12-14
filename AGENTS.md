# AGENTS.md — LivePaper

Directives permanentes pour tout agent IA (Copilot, Claude Code, Codex, Cursor, etc.) qui travaille sur ce dépôt.
Ce fichier contient les **règles stables**. Les **tâches** et leur avancement sont dans [`TASKS.md`](./TASKS.md).

## 0. Protocole de démarrage (à chaque session)

1. Lis ce fichier en entier.
2. Lis `TASKS.md` : état actuel, tâches en cours, journal.
3. Vérifie l'état réel du code (`git log`, `git status`, `cargo build`) : `TASKS.md` peut être en retard sur le code, corrige-le si c'est le cas.
4. Prends **une seule tâche** : celle marquée `[~]` (en cours), sinon la première `[ ]` de la priorité la plus haute (P0 avant P1, etc.). Si l'utilisateur te donne une tâche précise, elle prime.
5. Travaille, vérifie, puis **mets à jour `TASKS.md`** (voir section 7) avant de conclure.

## 1. Le projet en bref

**LivePaper** est un fond d'écran animé (vidéo / image / GIF) **local** pour **Windows**.
Il pilote `mpv.exe` en l'incrustant comme fenêtre enfant du bureau (Progman / WorkerW), avec une interface `egui` et une CLI `clap`.

- Langage : Rust, édition 2024 (version minimale : voir `rust-version` dans `Cargo.toml`)
- UI : `eframe` / `egui` 0.32 + `rfd`
- CLI : `clap` 4 (derive)
- Win32 : `winapi` 0.3
- Config : `serde` + `serde_json`, JSON dans `%APPDATA%`
- Contrôle de mpv : processus enfant + IPC par named pipe (`--input-ipc-server`)
- Plateforme : **Windows 10 / 11 uniquement** (y compris Windows 11 24H2+)
- Langue de l'interface et des messages utilisateur : **français**

### Architecture

| Fichier            | Rôle                                                                 |
| ------------------ | -------------------------------------------------------------------- |
| `src/main.rs`      | Point d'entrée, parsing CLI, bascule CLI / GUI, console parente      |
| `src/gui.rs`       | Interface egui : thème, bibliothèque, barre d'actions, drag & drop, réglages, raccourcis |
| `src/engine.rs`    | `Engine` : lance / arrête mpv, pause / reprise via IPC, PID persistant |
| `src/workerw.rs`   | Fenêtre bureau (Progman/WorkerW), écrans, comportements de fenêtre, rotation |
| `src/config.rs`    | `Config` : bibliothèque, fond sélectionné, chemin de mpv, réglages   |
| `src/library.rs`   | Filtrage / tri de la bibliothèque, surveillance des dossiers         |
| `src/media.rs`     | Extensions médias, `is_media` / `is_video` centralisés               |
| `src/thumbnail.rs` | Miniatures asynchrones (images et première frame vidéo), cache disque |
| `src/tray.rs`      | Icône et menu de zone de notification, commandes en arrière-plan     |
| `src/autostart.rs` | Démarrage automatique avec Windows (clé HKCU Run)                    |
| `src/theme.rs`     | Couleur d'accent partagée                                            |

Flux : `Config::load` → `Engine::apply` → `workerw::find_target` → `mpv --wid=<hwnd>` → `workerw::attach_layered`.

## 2. Règle n°1 : le projet doit compiler

Avant de terminer une tâche :

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo build
cargo test
```

- Si tu ne peux pas les exécuter (pas de toolchain, pas de Windows), **dis-le clairement** et ne prétends jamais qu'un code compile ou fonctionne sans l'avoir vérifié.
- Le code Win32 / mpv ne peut être validé que sous Windows. Indique dans `TASKS.md` ce qui est « vérifié » et ce qui est « non testé ».
- **Relis ton propre diff avant de conclure** (`git diff`). Une modification d'UI ne doit jamais déplacer, dupliquer ou supprimer des éléments existants sans que ce soit voulu. Vérifie notamment que chaque variable déclarée est utilisée (pas de code mort, pas de warning).

## 3. Conventions de code

### Rust

- Code idiomatique, `cargo fmt` sans exception, zéro warning clippy.
- Pas de `unwrap()` / `expect()` hors tests ; propage les erreurs avec `Result`.
- Ne jette pas silencieusement les erreurs (`let _ =` sur `save()` à remplacer progressivement).
- Tout bloc `unsafe` est minimal, isolé dans `workerw.rs` (ou module Win32 dédié) et commenté `// SAFETY:`.
- Pas de duplication (extensions médias, `is_media`, `is_video` : à centraliser).
- Code Win32 derrière `#[cfg(windows)]` quand c'est pertinent.
- Messages utilisateur : français, accents corrects. Identifiants et commentaires : cohérents au sein d'un fichier.
- Fonctions courtes ; sépare la logique pure (testable) du code Win32 / UI.

### Dépendances

- N'ajoute une dépendance que si elle apporte un vrai gain, et justifie-la dans le commit.
- Ne change pas le profil `release` (taille minimale) sans mesure.
- Commit `Cargo.lock` avec le code.

### Git

- Commits petits et atomiques, format `type: description` (`fix:`, `feat:`, `refactor:`, `docs:`, `chore:`). **Un sujet par commit** : ne mélange pas correctif, fonctionnalité et documentation.
- Ne commit jamais `target/`, de binaires mpv, de gros médias ni de fichiers de config personnels.

## 4. Directives UI / UX

Thème sombre actuel (fond `#111118`, cartes `#1C1C28`, accent indigo `#6366F1`, badges bleu ciel = vidéo, vert = image). **Conserve cette identité visuelle** et améliore-la.

- **Couleurs** : uniquement via les constantes en tête de `gui.rs` (ou un module `theme.rs`).
- **Retour utilisateur** : chaque action (ajout, application, suppression, pause, erreur) produit un message de statut clair. Aucune erreur silencieuse.
- **UI non bloquante** : scan de dossier, miniatures, lancement de mpv hors du thread UI, avec indicateur de progression.
- **Redimensionnement** : utilisable de 580×380 à plein écran.
- **Accessibilité** : contraste suffisant, texte lisible, actions principales au clavier.
- **Actions destructives** (Supprimer) : confirmation ou annulation possible.
- **Structure de l'écran** : en-tête (titre + compteur) / liste de cartes (une par fond : badge, nom, dossier, Appliquer, Supprimer) / barre d'actions en bas (Ajouter, Lecture-Pause, Aléatoire, Arrêter, statut). Ne mets pas la barre d'actions dans les cartes.
- Vocabulaire français cohérent : « fond », « bibliothèque », « appliquer », « arrêter », « pause ».

## 5. Directives de fonctionnement

- Le fond d'écran ne doit **jamais** faire planter ni figer le bureau. Toute erreur Win32 / mpv est rattrapée et reportée à l'utilisateur.
- `mpv` ne doit jamais rester orphelin (fermeture de la fenêtre, `--stop`, crash).
- Ne tue pas les mpv de l'utilisateur : préfère cibler le PID lancé par LivePaper plutôt que `taskkill /IM mpv.exe`.
- Chemins : `PathBuf` / `Path` uniquement ; gère espaces et Unicode.
- Compatibilité Windows : tout changement dans `workerw.rs` reste compatible avec les deux structures du bureau (WorkerW classique et `SHELLDLL_DefView` sous Progman sur Windows 11 24H2+). Documente la version de Windows testée.
- Config : rétro-compatible, nouveaux champs avec `#[serde(default)]`, sauvegarde `.bak` avant écriture.
- Performances : économise CPU / GPU (décodage matériel, pause en plein écran, limite de FPS).
- Sécurité : jamais de commande shell construite depuis une entrée utilisateur ; arguments passés à `Command::arg` séparément.
- Un seul fond actif à la fois : le nom du named pipe IPC est propre à chaque `Engine` (PID + compteur) et persisté avec le PID pour les lancements CLI détachés ; toute évolution multi-instance (multi-écrans) doit conserver cette unicité.

## 6. À ne pas faire

- Pas de portage hors Windows sans demande explicite.
- Pas de remplacement de `mpv` sans discussion.
- Pas de télémétrie, de réseau automatique ni de téléchargement silencieux.
- Pas de secrets, de chemins personnels ni de binaires committés.
- Pas de code mort, de blocs dupliqués ni de `TODO` sans explication.
- Pas de suppression de fonctionnalité existante (CLI, drag & drop, thème, pause) sans accord explicite.
- Ne supprime ni ne réécris l'historique de `TASKS.md` (voir section 7).

## 7. Gestion de `TASKS.md` (obligatoire)

`TASKS.md` est le tableau de bord du projet : tu dois le **lire au début** et le **mettre à jour à la fin** de chaque session.

Règles :

1. **Statuts** : `[ ]` à faire · `[~]` en cours · `[x]` terminé · `[!]` bloqué (ajoute la raison à côté).
2. **Une seule tâche `[~]` à la fois.** Passe-la en `[x]` seulement si les critères de la section 8 sont remplis.
3. Ne coche jamais une tâche non vérifiée. Si le code compile mais n'a pas été testé sous Windows, écris `[x]` + la mention « non testé sous Windows ».
4. **Journal** : ajoute en bas de `TASKS.md` une ligne datée (la plus récente en premier) : date, tâche(s) concernée(s), ce qui a été fait, ce qui reste, hash du commit si connu.
5. **Nouvelles tâches** : si tu découvres un bug ou une amélioration, ajoute-la dans la bonne priorité avec un identifiant suivant (ex. `P1-07`). Ne renumérote jamais les tâches existantes.
6. **Régressions** : si tu constates qu'une tâche cochée est cassée, repasse-la en `[ ]` avec une note, ou crée une tâche `P0` de correction.
7. Garde `TASKS.md` factuel et court : pas de roman, une phrase par point.
8. Si le code et `TASKS.md` se contredisent, **le code fait foi** : corrige `TASKS.md`.

## 8. Définition de « terminé »

Une tâche est terminée quand :

- [ ] le code compile sans warning (`cargo build`, `cargo clippy -D warnings`) ;
- [ ] `cargo fmt` passe, les tests passent, les nouveaux comportements sont testés quand c'est possible ;
- [ ] le diff a été relu (rien de déplacé, dupliqué ou supprimé par erreur) ;
- [ ] le comportement est vérifié sous Windows, ou la limite de vérification est indiquée ;
- [ ] `README.md`, `AGENTS.md` et `TASKS.md` sont à jour si nécessaire ;
- [ ] le message de commit explique le pourquoi.
