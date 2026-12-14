# Structure du dépôt — LivePaper

**Dernière régénération :** 14 décembre 2026

```
LivePaper/
├── .github/
│   └── workflows/
│       └── ci.yml                  # CI Windows : fmt, clippy, build, test (Rust 1.95)
├── Tools/
│   ├── monitor.ps1                 # Mesure CPU / RAM / GPU de LivePaper et mpv (JSON)
│   └── mesures/
│       ├── 1/                      # Relevés du 03/12/2026, avant correctif tray
│       ├── 2/                      # Relevés intermédiaires (thread principal saturé)
│       └── 3/                      # Relevés après correctif : 0 % CPU en tray
├── assets/
│   ├── icon.ico                    # Icône de l'exécutable (winres)
│   └── icon.png                    # Icône fenêtre et zone de notification
├── src/
│   ├── autostart.rs                # Démarrage avec Windows (HKCU Run)
│   ├── config.rs                   # Configuration JSON (%APPDATA%\LivePaper)
│   ├── engine.rs                   # Lancement / arrêt / pause de mpv via IPC
│   ├── gui.rs                      # Interface egui : bibliothèque, réglages, raccourcis
│   ├── library.rs                  # Filtrage, tri et surveillance des dossiers
│   ├── main.rs                     # Point d'entrée, CLI clap, bascule GUI
│   ├── media.rs                    # Extensions et détection des types de médias
│   ├── theme.rs                    # Couleur d'accent partagée
│   ├── thumbnail.rs                # Miniatures asynchrones et cache disque
│   ├── tray.rs                     # Icône et menu de zone de notification
│   └── workerw.rs                  # Bureau Win32 (Progman/WorkerW), écrans, comportements
├── vendor/
│   └── mpv.exe                     # mpv embarqué (Git LFS), copié à côté de l'exe au build
├── wix/
│   ├── License.rtf                 # Licence affichée par l'installeur
│   └── main.wxs                    # Définition de l'installeur MSI (cargo wix)
├── .gitattributes                  # Git LFS pour vendor/mpv.exe
├── .gitignore
├── AGENTS.md                       # Règles permanentes pour les agents IA
├── Cargo.lock
├── Cargo.toml
├── LICENSE                         # MIT
├── README.md
├── Structure.md                    # Ce fichier
├── TASKS.md                        # Tableau de bord des tâches et journal
├── build.rs                        # Ressources Windows (icône, métadonnées) + copie de mpv
└── icon.py                         # Génération de l'icône
```

Flux principal : `Config::load` → `Engine::apply` → `workerw::find_target` → `mpv --wid=<hwnd>` → `workerw::attach_layered`.
