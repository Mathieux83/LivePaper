# LivePaper

Fond d'écran animé **local** pour Windows : vidéo, image ou GIF en arrière-plan du bureau, piloté par [mpv](https://mpv.io/) incrusté derrière les icônes (Progman / WorkerW). Interface [egui](https://github.com/emilk/egui), CLI [clap](https://github.com/clap-rs/clap), écrit en Rust.

Aucun réseau, aucune télémétrie : tes médias restent sur ta machine.

## Aperçu

![Bibliothèque LivePaper](docs/screenshots/Landing.png)

*La bibliothèque : recherche, filtres, miniatures et application du fond en un clic.*

![Réglages mpv](docs/screenshots/MPV%20settings.png)

*Les réglages mpv : audio, cadrage, limite de FPS, décodage matériel.*

![Menu de la zone de notification](docs/screenshots/Tray.png)

*Le menu de la zone de notification : appliquer, pause, aléatoire, arrêter, quitter.*

## Fonctionnalités

- **Bibliothèque** : recherche par nom ou chemin, filtres (tous / vidéos / images), tri par nom ou date d'ajout, drag & drop de fichiers.
- **Dossiers surveillés** : import récursif depuis l'interface, nouveaux médias détectés en arrière-plan (scan toutes les 30 secondes).
- **Miniatures** : aperçus d'images et première frame des vidéos générés hors du thread UI, avec cache disque local (96 textures maximum en mémoire).
- **Zone de notification** : fermer la fenêtre masque LivePaper sans arrêter le fond ; le menu permet d'appliquer, mettre en pause, choisir un fond aléatoire, arrêter ou quitter.
- **Rotation automatique** : changement de fond toutes les 1 à 1 440 minutes, active même fenêtre masquée, suspendue en pause.
- **Comportements de fenêtre** : réaction configurable face aux applications en plein écran ou maximisées (voir plus bas).
- **Réglages mpv** : audio et volume, cadrage (automatique / remplir / ajuster / étirer), limite de FPS (10–120), décodage matériel, chemin de `mpv.exe`.
- **Multi-écrans** : fond sur un écran précis ou étendu à tous.
- **Démarrage avec Windows** : option « Lancer avec Windows » qui réapplique le dernier fond (`--apply-last`).
- **CLI** : ajout, liste, application, aléatoire et arrêt ciblé du mpv lancé par LivePaper.
- **Raccourcis clavier** (hors saisie de texte) : Ctrl+O ajouter des fichiers, Ctrl+Maj+O ajouter un dossier surveillé, Ctrl+Espace pause/reprise, Ctrl+R aléatoire, Ctrl+S arrêter, Ctrl+Entrée appliquer la sélection, Ctrl+F rechercher.

Les images sont recadrées proportionnellement pour remplir l'écran (pas de bandes noires, pas de déformation) ; les vidéos conservent leur cadrage sauf réglage contraire.

## Installation

Les versions publiées sont sur la [page Releases](https://github.com/Mathieux83/LivePaper/releases) : installeur `LivePaper-X.Y.Z-setup.msi` (recommandé) ou archive portable `LivePaper-X.Y.Z-portable.zip` (`LivePaper.exe` + `mpv.exe`, à décompresser où tu veux), sommes SHA256 dans `SHA256SUMS.txt`. Pour compiler toi-même, deux options :

### Compiler depuis les sources

Prérequis : Rust **1.95** ou plus récent, [Git LFS](https://git-lfs.com/) (pour `vendor/mpv.exe`), Windows 10/11.

```powershell
git clone https://github.com/Mathieux83/LivePaper.git
cd LivePaper
git lfs pull
cargo build --release
```

Le binaire est `target\release\LivePaper.exe`. Le script de build copie automatiquement `vendor\mpv.exe` à côté de l'exécutable : l'installation est autonome, aucun mpv à installer séparément.

### Générer l'installeur MSI

Le dépôt contient une définition WiX (`wix\main.wxs`) qui embarque `LivePaper.exe` et `mpv.exe` :

```powershell
cargo install cargo-wix
cargo wix
```

L'installeur est généré dans `target\wix`. Il requiert le [WiX Toolset](https://wixtoolset.org/) installé sur la machine de build.

### Publier une version (mainteneur)

La publication est automatisée par `.github/workflows/release.yml` : pousser un tag `vX.Y.Z` construit le MSI et l'archive portable sur un runner Windows, puis crée la release GitHub avec les sommes SHA256.

```powershell
# 1. Bump la version dans Cargo.toml (ex. 0.3.0), puis :
git add Cargo.toml Cargo.lock
git commit -m "release: v0.3.0"
git push
# 2. Tag et pousse le tag (le workflow vérifie tag == version Cargo.toml) :
git tag v0.3.0
git push origin v0.3.0
```

Un lancement manuel du workflow (*Actions → Release → Run workflow*) construit les mêmes fichiers en artefacts téléchargeables, sans publier de release : pratique pour tester le pipeline.

### Utiliser un autre mpv

Par défaut, LivePaper cherche `mpv.exe` à côté de son propre exécutable. Tu peux pointer vers un autre mpv officiel depuis **Réglages mpv** ou via le champ `mpv` de la configuration. `mpv.net` est refusé : seul le mpv officiel est compatible.

## Comportement face aux applications au premier plan

Pour ne pas gaspiller de GPU pendant un jeu ou une vidéo, LivePaper distingue deux situations, configurables séparément dans **Réglages mpv → Comportement des fenêtres** :

| Situation | Détection |
| --- | --- |
| Application en plein écran | La fenêtre active couvre tout le moniteur, sans barre de titre |
| Application maximisée | La fenêtre active est agrandie mais conserve sa barre de titre |
| Bureau, barre des tâches, vue des tâches | Ignorés |

Chaque situation accepte trois comportements : **Continuer** (défaut), **Mettre en pause** (reprise automatique à la sortie) ou **Arrêter** (mpv fermé puis relancé au retour sur le bureau). Une pause manuelle n'est jamais annulée par ces automatismes. La détection tourne dans un thread dédié, une fois par seconde, y compris fenêtre masquée dans la zone de notification.

## CLI

Sans argument, l'interface graphique se lance. Avec des arguments, LivePaper exécute la commande puis rend la main au terminal ; le mpv lancé est détaché et son PID est mémorisé dans `%APPDATA%\LivePaper\livepaper.pid`, ce qui permet à `--stop` de n'arrêter que le mpv de LivePaper (jamais tes autres mpv).

```powershell
LivePaper.exe --add "C:\Wallpapers"   # ajoute un fichier ou un dossier (récursif)
LivePaper.exe --list                  # liste la bibliothèque, numérotée
LivePaper.exe --set 1                 # applique le fond n°1 (ou un chemin / nom de fichier)
LivePaper.exe --random                # applique un fond aléatoire
LivePaper.exe --apply-last            # réapplique le dernier fond sélectionné
LivePaper.exe --stop                  # arrête le mpv lancé par LivePaper
```

## Configuration

`%APPDATA%\LivePaper\config.json` — tous les champs sont optionnels, les valeurs par défaut s'appliquent aux champs absents :

```json
{
  "library": ["C:\\Wallpapers\\fond.mp4"],
  "selected": "C:\\Wallpapers\\fond.mp4",
  "mpv": "C:\\Tools\\mpv\\mpv.exe",
  "display": null,
  "rotation_interval_minutes": null,
  "fullscreen_behavior": "pause",
  "maximized_behavior": "continue",
  "watched_folders": ["C:\\Wallpapers"],
  "mpv_settings": {
    "audio_enabled": false,
    "volume": 100,
    "fit_mode": "automatic",
    "max_fps": null,
    "hwdec_enabled": true
  }
}
```

Chaque sauvegarde conserve la version précédente dans `config.json.bak`. Une configuration JSON invalide n'est jamais écrasée silencieusement : elle est copiée dans le `.bak` et l'erreur est affichée. Au premier lancement, une ancienne configuration `%APPDATA%\LocalWallpaper` est copiée vers le nouveau dossier, sans supprimer les originaux.

## Dépannage

- **« mpv.exe introuvable »** : vérifie qu'un `mpv.exe` officiel se trouve à côté de `LivePaper.exe`, ou choisis-le dans **Réglages mpv**. Si tu as compilé depuis les sources, lance `git lfs pull` pour récupérer `vendor\mpv.exe`.
- **« mpv.net n'est pas compatible »** : remplace mpv.net par le [mpv officiel](https://mpv.io/installation/).
- **Le fond ne s'affiche pas** : LivePaper cible Windows 10/11, y compris Windows 11 24H2+ (icônes sous Progman). Redémarre LivePaper après un redémarrage d'Explorer, et vérifie que le fichier existe toujours (les fonds supprimés du disque restent listés mais ne peuvent pas être appliqués).
- **Le fond continue pendant un jeu** : règle **Réglages mpv → Comportement des fenêtres → Plein écran** sur « Mettre en pause » ou « Arrêter ».
- **Erreur de configuration au démarrage** : ouvre `%APPDATA%\LivePaper\config.json`, corrige le JSON, ou restaure `config.json.bak` par-dessus.
- **Consommation CPU** : fenêtre masquée dans la zone de notification, LivePaper doit rester à ~0 % CPU. Tu peux le vérifier avec le script de mesure du dépôt : `Tools\monitor.ps1 -Media video -Window tray` (mesures de référence dans `Tools\mesures\3` : 0 % CPU en tray vidéo et image après le correctif du 3 décembre 2026).

## Développement

- `AGENTS.md` : règles permanentes du projet (conventions, définition de « terminé »).
- `TASKS.md` : tableau de bord des tâches (P0 → P3) et journal.
- Vérifications avant de conclure une tâche : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`, `cargo build`, `cargo test` (CI GitHub Actions sur `windows-latest`, Rust 1.95).
- Le code Win32/mpv ne peut être validé que sous Windows ; les tâches non vérifiées visuellement sont signalées comme telles dans `TASKS.md`.

## Licence

[MIT](LICENSE) — © 2026 Mathieux. mpv est un projet tiers, distribué sous ses propres licences (GPL/LGPL selon les builds) ; consulte la licence du binaire `vendor\mpv.exe` avant toute redistribution.
