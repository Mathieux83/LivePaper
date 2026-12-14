# eframe vendorisé et patché

Copie de `eframe 0.32.3` (crates.io, licences MIT/Apache-2.0 d'origine
conservées dans le crate) avec **une modification fonctionnelle**, dans
`eframe-0.32.3/src/native/run.rs`, fonction `check_redraw_requests` :

Quand il ne reste aucune échéance de repaint, le `ControlFlow` winit est
ramené à `Wait`. Sans ce retour, le `Poll` posé à l'échéance d'un repaint
reste actif indéfiniment si le `RedrawWindow` ne livre pas de `WM_PAINT`
(cas d'une fenêtre masquée sous Windows) : la boucle d'événements tourne
à vide et consomme un cœur entier en tray (LivePaper P3-00, diagnostiqué
le 14/12/2026 : `update()` jamais rappelé, un thread à 100 %).

Modification annexe, sans effet fonctionnel pour LivePaper :
`data/icon.png` (icône egui par défaut, jamais affichée car LivePaper
définit sa propre icône) est remplacée par un PNG 1×1 transparent intégré
en tableau d'octets dans `src/native/epi_integration.rs`, pour garder le
crate vendorisé en texte seul.

Le patch est appliqué via `[patch.crates-io]` dans le `Cargo.toml` racine.

## Lors d'une montée de version d'eframe

1. Remplacer `vendor/eframe-<version>` par la nouvelle version crates.io.
2. Réappliquer la modification ci-dessus dans `src/native/run.rs`
   (chercher `check_redraw_requests`, ajouter le `else { Wait }`).
3. Mettre à jour le chemin dans `[patch.crates-io]`, régénérer
   `Cargo.lock`, et re-vérifier le comportement tray (fermeture par la
   croix après défilement/application, CPU à 0 % en tray).
4. Si une version amont corrige le piège `Poll` fenêtre masquée,
   supprimer ce dossier et la section `[patch.crates-io]`.
