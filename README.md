# LivePaper

Fond d'écran vidéo ou image local pour Windows, basé sur mpv et egui.

La bibliothèque affiche des miniatures d'images et la première frame des vidéos ; leur génération est asynchrone et le cache est conservé localement.

Lorsque l'icône est disponible, fermer la fenêtre masque LivePaper dans la zone de notification sans arrêter le fond. Le menu de l'icône permet d'appliquer le fond sélectionné, de mettre en pause ou reprendre, de choisir un fond aléatoire, d'arrêter le fond ou de quitter en l'arrêtant.

La case **Lancer avec Windows** active le démarrage automatique pour l'utilisateur courant et réapplique le dernier fond via `--apply-last`.

Le sélecteur **Écran cible** permet de choisir un écran précis ou d'étendre le fond à tous les écrans.

## Comportement lors d'une application au premier plan

LivePaper peut réagir automatiquement quand une autre application passe au
premier plan, par exemple pour ne pas gaspiller de GPU pendant une partie ou
une vidéo. Deux situations sont distinguées et configurables séparément dans
**Réglages mpv → Comportement des fenêtres** :

| Situation                                | Détection                                                              |
| ---------------------------------------- | ---------------------------------------------------------------------- |
| Application en plein écran               | La fenêtre active couvre tout le moniteur et n'a pas de barre de titre |
| Application maximisée                    | La fenêtre active est agrandie mais conserve sa barre de titre         |
| Bureau, barre des tâches, vue des tâches | Ignorés, aucun comportement appliqué                                   |

Chaque situation accepte trois comportements :

| Comportement    | Effet sur le fond                                                |
| --------------- | ---------------------------------------------------------------- |
| Continuer       | Le fond continue de jouer normalement                            |
| Mettre en pause | mpv est mis en pause, le fond reprend à la sortie                |
| Arrêter         | mpv est fermé et relancé automatiquement au retour sur le bureau |

Les valeurs par défaut sont `Continuer` pour les deux situations, donc aucun
changement de comportement tant que rien n'est configuré.

Une pause ou un arrêt déclenché par LivePaper n'interfère pas avec tes actions
manuelles : si tu as mis le fond en pause toi-même, LivePaper ne le reprendra
pas à la fin du plein écran.

La détection s'exécute dans un thread dédié, une fois par seconde. Elle continue
de fonctionner quand la fenêtre LivePaper est réduite dans la zone de
notification.

## Rotation automatique

La rotation change de fond à intervalle régulier, entre 1 minute et 24 heures,
parmi les médias de la bibliothèque. Elle fonctionne elle aussi fenêtre masquée,
et s'interrompt si le fond est en pause ou arrêté.

La rotation repart de zéro à chaque lancement de LivePaper.

---

Le panneau **Réglages mpv** permet aussi de définir séparément le comportement du fond face à une application en plein écran ou maximisée : **Continuer**, **Arrêter** ou **Mettre en pause**. Les options **Arrêter** réappliquent le fond sélectionné lorsque l'application quitte cet état. Les réglages mpv permettent d'activer l'audio et son volume, de choisir le cadrage (automatique, remplir, ajuster ou étirer), de limiter la cadence de sortie entre 10 et 120 FPS, de sélectionner `mpv.exe` et d'activer ou désactiver le décodage matériel. Par défaut, les deux comportements de fenêtre sont sur **Continuer** ; le reste conserve ses valeurs actuelles : audio désactivé, images recadrées pour remplir l'écran, vidéos ajustées, limite FPS désactivée et décodage matériel automatique. La limite FPS filtre les images affichées, mais ne garantit pas une réduction équivalente du travail de décodage.

Une pause automatique reprend la lecture à la sortie de l'état configuré, sans annuler une pause manuelle déjà active.

La bibliothèque permet de rechercher par nom ou chemin, de filtrer par type et de trier par nom ou date d'ajout. **Ajouter → Dossier surveillé…** importe récursivement les médias pris en charge ; les nouveaux fichiers sont détectés en arrière-plan au plus tard au prochain scan (toutes les 30 secondes). La liste des dossiers surveillés se gère depuis le bouton **Dossiers**.

La suppression d'un fond demande confirmation et ne supprime que son entrée dans la bibliothèque ; le fichier original reste sur le disque.

Raccourcis clavier (hors saisie de texte) : **Ctrl+O** ajoute des fichiers, **Ctrl+Maj+O** ajoute un dossier surveillé, **Ctrl+Espace** met en pause ou reprend, **Ctrl+R** applique un fond aléatoire, **Ctrl+S** arrête la lecture et **Ctrl+Entrée** applique le fond sélectionné. **Ctrl+F** place le curseur dans la recherche.

## Prerequis pour build

- Rust 1.95 ou plus récent
- `mpv.exe` place a cote du binaire final, ou chemin absolu dans `config.json`

Si `mpv.exe` est absent ou incompatible, l'interface affiche un diagnostic, permet de choisir l'exécutable et propose le lien officiel d'installation.

## Compilation

```bash
cargo build --release
```

Le binaire est dans `target/release/livepaper.exe`.

## CLI

> Le CLI ne consome pas de ram car pas de PID il execute seulement une commande.
> Uniquement Mpv sera utilisé.

```bash
livepaper.exe --add "C:\Wallpapers"
livepaper.exe --list
livepaper.exe --set 1
livepaper.exe --random
livepaper.exe --apply-last
livepaper.exe --stop
```

Sans argument, l'interface graphique se lance.

Les images qui ne correspondent pas au format de l'écran sont agrandies proportionnellement pour le remplir ; les bords excédentaires sont recadrés plutôt que remplacés par des bandes noires.

## Configuration

`%APPDATA%\LivePaper\config.json`

Au premier lancement, l'ancienne configuration située dans `%APPDATA%\LocalWallpaper` est copiée vers le nouveau dossier, sans supprimer les fichiers d'origine.
Chaque sauvegarde conserve la version précédente dans `config.json.bak`. Une configuration JSON invalide est préservée et signalée au lieu d'être remplacée silencieusement.

```json
{
	"library": ["C:\\Wallpapers\\fond.mp4"],
	"selected": "C:\\Wallpapers\\fond.mp4",
	"mpv": "C:\\Tools\\mpv\\mpv.exe"
}
```
