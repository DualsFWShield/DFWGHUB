# DFWGHub

> Remplacement léger de Logitech G HUB en Rust : pilote HID++ 2.0 direct, interface native GPUI, zone de notification et CLI complète — sans Electron.

![DFWGHub, onglet Boutons & macros : les 11 boutons du G502 X PLUS sont remappables, remap universel actif](artifacts/dfwghub-boutons-actif.png)

## En bref

- **Binaire unique** : `DFWGHub.exe` release = **20,5 Mo** (21 497 856 octets) contre **648 Mo** pour G HUB dans `C:\Program Files\LGHUB` et **1,5 Go** de données dans `C:\ProgramData\LGHUB` sur ce poste.
- **Mémoire** : environ **62 Mo** de mémoire de travail en mode démo, fenêtre ouverte (build release, mesure `Get-Process` après 10 à 15 s de fonctionnement).
- **Aucune dépendance Electron / Chromium** : rendu natif GPUI (`gpui-pre`), présentation inspirée d'OpenLogi.
- **Les 11 boutons physiques du G502 X PLUS sont remappables**, y compris les deux palettes latérales et les trois boutons G7/G8/G9 — plus aucun bouton « firmware uniquement » quand le remap universel est actif.
- **Aucune fenêtre de console** : `DFWGHub.exe` est une application fenêtrée (sous-système GUI) ; lancé depuis l'Explorateur ou l'installateur, il n'ouvre que son interface. Les sous-commandes CLI se rattachent à la console parente pour afficher leurs résultats.
- **Vit dans la zone de notification** : fermer la fenêtre laisse DFWGHub tourner ; l'icône affiche en direct le pourcentage de batterie de la souris ; le menu de l'icône permet d'ouvrir, de mettre les remappings en pause ou de quitter proprement (la souris est rendue à son firmware).
- **Se met à jour toute seule** : l'onglet « Mises à jour » interroge la dernière release GitHub, télécharge l'exécutable portable et remplace la version en cours, puis redémarre DFWGHub.
- **56 tests automatisés** (27 pour la bibliothèque `logi-hid`, 29 pour `DFWGHub` dont 3 ignorés par défaut : un outil d'aperçu graphique et deux tests réseau réels).
- **Deux briques** : une bibliothèque HID++ 2.0 réutilisable (`crates/logi-hid`) et l'application (`crates/dfwghub`), pilotable en GUI ou en CLI.

## Installation

Deux formats sont publiés dans chaque release GitHub (**Releases** du dépôt) :

- **Installateur** `DFWGHub-Setup-<version>-build.<N>.exe` : installation par utilisateur dans `%LOCALAPPDATA%\Programs\DFWGHub`, sans droits administrateur. Propose un raccourci Bureau (coché) et le lancement au démarrage de session (décoché par défaut). Ajoute une entrée « Applications » et un désinstalleur ; la désinstallation laisse la configuration intacte. Refuse de s'installer ou de se désinstaller tant que DFWGHub tourne : le quitter d'abord depuis l'icône de notification.
- **Exécutable portable** `DFWGHub-<version>-build.<N>-portable.exe` : le binaire seul, à lancer où l'on veut ; il crée sa configuration dans `%APPDATA%\DFWGHub\config.json`.

Une fois DFWGHub installé (installateur ou portable), plus besoin de retélécharger l'installateur depuis GitHub à chaque fois : l'onglet **Mises à jour** de l'application télécharge et installe la nouvelle version à la place de l'actuelle (voir [Mises à jour intégrées](#mises-à-jour-intégrées)).

## Aperçu de l'interface

| | |
|---|---|
| ![Périphériques](artifacts/dfwghub-peripheriques.png) Périphériques : identité, firmware, batterie, profils embarqués, fonctions HID++ | ![Capteurs & molette](artifacts/dfwghub-capteurs.png) Capteurs & molette : DPI, paliers, taux de rapport, SmartShift |
| ![Boutons & macros](artifacts/dfwghub-boutons.png) Boutons & macros : schéma interactif, 11 boutons, actions | ![Éclairage](artifacts/dfwghub-eclairage.png) Éclairage RGB (expérimental) |
| ![Profils & applications](artifacts/dfwghub-profils.png) Profils & applications : bascule par application, éditeur | ![Journal](artifacts/dfwghub-journal.png) Journal des opérations |
| ![Mises à jour](artifacts/dfwghub-mises-a-jour.png) Mises à jour : version installée, dépôt GitHub, recherche et installation | Capture prise sans dépôt configuré : l'état « Aucun dépôt configuré » et l'encadré signalant un build local |

Captures prises en mode démo (`--demo`) : le périphérique affiché est simulé.

## État de vérification (à lire avant de parler de parité complète)

| Domaine | État | Détail |
|---|---|---|
| Protocole HID++ 2.0 (découverte, fonctions, erreurs) | Testé + matériel réel | 27 tests unitaires sur simulateur ; séquence de fonctions du G502 X PLUS lue en direct |
| Détection, identité, firmware, batterie | Vérifié sur G502 X PLUS | Lecture réelle (batterie ~44 %, sans fil) |
| DPI, paliers, taux de rapport | Vérifié sur matériel réel | Écritures/lectures réelles (3200 DPI, 1000 Hz) |
| Profils embarqués (lecture, mode hôte, activation) | Vérifié sur matériel réel | Dump de la mémoire embarquée, CRC contrôlés ; **aucune écriture** en mémoire embarquée |
| SmartShift | Lecture seule sur G502 X PLUS | La fonction 0x2121 répond en lecture mais n'accepte pas d'écriture sur ce modèle : l'interface l'indique |
| Boutons : table des 11 emplacements et mappage 0x8110 | Vérifié sur matériel réel | Correspondance emplacement → bit d'espion → bouton établie par captures guidées ; mappage relu après écriture |
| Remap universel des 11 boutons (mode hôte + espion 0x8110 + hook souris) | Vérifié sur matériel réel et simulateur | Hook et espion vus en direct ; test automatisé de bout en bout sur simulateur (pilotage, DPI Shift maintenu, restauration) |
| Restauration à la sortie (pause, Quitter, Ctrl+C) | Vérifié sur simulateur + relecture réelle | Mappage usine et mode d'origine relus après arrêt du moteur ; test automatisé dédié |
| Interface graphique GPUI (7 onglets) | Vérifiée en démo | Chaque onglet ouvert et capturé ; interactions souris/clavier testées par automatisation |
| Batterie sur l'icône de notification | Rendue et testée, pas encore vue sur la vraie souris | Pastille arrondie colorée et chiffres blancs dessinés par GDI, relus sur planche d'aperçu en 16, 24 et 32 px ; couleurs, info-bulle et choix du pourcentage couverts par des tests ; le polling (20 s) et l'affichage réel dépendent de la lecture batterie du matériel |
| Mise à jour intégrée | Logique testée, API GitHub interrogée en réel | Normalisation du dépôt, comparaison des builds, choix de la pièce jointe portable, appel WinHTTP réel et message d'erreur 404 vérifiés ; le cycle complet téléchargement → remplacement → redémarrage attend une release publiée contenant `DFWGHub-…-portable.exe` |
| Zone de notification (icône, menu, pause, quitter) | Vérifiée en démo sous Windows 11 | Fermeture → fenêtre masquée, processus vivant ; clic → réouverture ; Pause/Reprendre persistant ; Quitter → code 0, icône retirée |
| Éclairage RGB (0x8071) | Expérimental | Séquence reprise de Solaar, non observée en vrai sur le matériel |
| Macros clavier | Simulateur uniquement | Envoi de touches synthétiques (Windows) ; non validées avec l'application réelle |
| Bascule par application | Simulateur + logique testée | Détection de la fenêtre au premier plan et bascule couvertes par les tests |
| Parcours physique complet des 11 boutons avec l'application finale | **Pas encore fait** | Chaque emplacement a été vu individuellement lors des captures ; un passage complet souris en main reste à faire |
| Autres modèles Logitech | Non testé | Le protocole est générique, mais seul un G502 X PLUS a été branché |

## Ce que DFWGHub sait faire

- Détecter les périphériques HID++ 2.0 (récepteurs Lightspeed, USB, Bluetooth), lire identité, firmware, batterie, fonctions exposées.
- Lire et régler DPI, paliers de DPI, taux de rapport (125 à 8000 Hz selon le matériel), éclairage RGB (expérimental).
- Lire les profils embarqués, repasser en mode hôte, activer un profil embarqué.
- **Remapper les 11 boutons physiques** du G502 X PLUS vers : action native, désactivé, touche ou raccourci clavier, macro, palier DPI suivant, bascule SmartShift, profil suivant.
- Faire tenir le **DPI Shift** sur le pavé G (emplacement 5) : tant que le bouton est tenu, le DPI passe au palier le plus bas configuré (ou 400 DPI à défaut), puis revient au relâchement.
- Gérer des **profils logiques** avec bascule automatique selon l'application au premier plan (DPI, taux, SmartShift, liaisons de boutons).
- Enregistrer et exécuter des **macros clavier** (`tap:`, `down:`, `up:`, `wait:`, `text:`).
- Vivre dans la **zone de notification** et rendre la souris proprement quand on quitte, sans fenêtre de console.
- Afficher la **batterie en direct sur l'icône** de notification : pastille colorée avec le pourcentage, relue toutes les 20 s, et info-bulle détaillée.
- Se **mettre à jour** depuis l'onglet « Mises à jour » en téléchargeant la dernière release GitHub et en redémarrant sur la nouvelle version.

## Les 11 boutons remappables (G502 X PLUS)

Un bouton physique n'est réellement remappable que si le logiciel peut à la fois **voir son appui** et **empêcher Windows de réagir à côté**. HID++ 2.0 offre les deux avec la fonction **0x8110 (Mouse Button Spy)** : on met la souris en mode hôte, on redirige chaque emplacement vers un bouton HID « muet » que Windows ignore, on démarre l'espion, et un hook souris global capture ces boutons pour les confier au moteur de DFWGHub, qui exécute la liaison choisie ou rejoue le comportement d'origine.

| Emplacement | Bouton | CID HID++ | Canal HID en remap universel | Comportement d'origine |
|---|---|---|---|---|
| 1 | Clic gauche | `0050` | 6 (muet, lu par l'espion) | Clic gauche |
| 2 | Clic droit | `0051` | 7 (muet, lu par l'espion) | Clic droit |
| 3 | Clic molette | `0052` | 8 (muet, lu par l'espion) | Clic molette |
| 4 | Palette arrière G4 | `0053` | 9 (muet, lu par l'espion) | Bouton X1 (retour) |
| 5 | Pavé G (repose-pouce) | `00C3` | 10 (muet, lu par l'espion) | DPI Shift maintenu |
| 6 | Palette avant G5 | `0056` | 11 (muet, lu par l'espion) | Bouton X2 (avancer) |
| 7 | Inclinaison gauche | `005B` | 12 (muet, lu par l'espion) | Molette horizontale −120 |
| 8 | Inclinaison droite | `005D` | 13 (muet, lu par l'espion) | Molette horizontale +120 |
| 9 | G9 (sous la molette) | `00C4` | 3, puis hook souris | Profil suivant |
| 10 | G8 (près du clic gauche) | `00C5` | 4, puis hook souris | DPI suivant |
| 11 | G7 (bas) | `00C6` | 5, puis hook souris | DPI précédent |

Notes :

- Les emplacements 9 à 11 ne sont pas exposés par l'espion sur ce modèle : ils passent par les canaux X1/X2/clic molette, que le hook intercepte et avale pendant le remap.
- Le petit bouton rond au-dessus du G9, sous la molette, ne fait pas partie des 11 emplacements remappables.
- Les événements injectés par DFWGHub lui-même sont ignorés par le hook (pas de boucle).
- Le mappage usine du profil embarqué 1 (boutons 1 à 11 dans l'ordre) est conservé dans la mémoire de la souris : rien n'y est écrit.

### Activer le remap universel

1. Onglet **Boutons & macros**, interrupteur **« Activer les remappings des boutons définis dans le profil actif »**. Le réglage est enregistré dans la configuration (`routing_enabled`) et réappliqué au démarrage.
2. Cliquer un point du schéma (ou une carte) puis choisir l'action dans le panneau de droite.
3. En pause (interrupteur éteint, ou entrée **« Mettre les remappings en pause »** du menu de l'icône) : l'espion est arrêté, le mappage usine est réécrit, le mode d'origine est restauré, les actions maintenues sont relâchées.

## Zone de notification

- Fermer la fenêtre (croix) **masque** DFWGHub : il continue de tourner dans la zone de notification. Aucune fenêtre de console n'accompagne l'application.
- **Batterie en direct sur l'icône** : dès qu'un pourcentage est connu pour la souris, l'icône devient une pastille arrondie portant le pourcentage en chiffres blancs — verte en charge, rouge à 15 % ou moins, orange à 30 % ou moins, bleue au-delà. La batterie est relue toutes les 20 s ; si la souris est en veille profonde et ne répond pas, le dernier pourcentage connu reste affiché. L'info-bulle indique par exemple « DFWGHub — batterie 44 % (en charge) — remappings actifs ».
- Clic gauche sur l'icône : réaffiche la fenêtre. Clic droit : menu **Ouvrir DFWGHub**, **Mettre les remappings en pause / Reprendre les remappings**, **Quitter**.
- **Quitter** arrête proprement le moteur : le remap universel est désactivé et la souris est rendue à son firmware avant la sortie du processus (attente bornée à 6 s si la souris ne répond plus).
- `DFWGHub run` en console se termine de la même façon sur Ctrl+C / Ctrl+Arrêt.
- Windows 11 range les nouvelles icônes dans le tiroir « afficher les icônes cachées » : y épingler DFWGHub si vous voulez l'icône en permanence sur la barre des tâches.

## Mises à jour intégrées

L'onglet **Mises à jour** évite de retélécharger l'installateur depuis GitHub à chaque fois :

- **Dépôt source** : renseigner `propriétaire/dépôt` (ou l'URL GitHub complète) dans l'onglet ; la valeur est enregistrée dans `config.json` (`update_repo`). À défaut, la variable d'environnement `DFWGHUB_UPDATE_REPO` puis la constante `DEFAULT_UPDATE_REPO` de `crates/dfwghub/src/update.rs` sont utilisées (cette constante est vide tant que le dépôt GitHub n'est pas connu).
- **Version** : chaque build publié par la CI porte l'identifiant `<version>-build.<N>` (exemple : `0.1.0-build.12`), intégré au binaire via `DFWGHUB_BUILD_ID`. La comparaison se fait sur la version puis sur le numéro de build, sans rétrogradation ; un build local sans identifiant (simple `0.1.0`) est considéré comme antérieur au premier build CI de la même version.
- **Recherche** : au démarrage et via « Rechercher une mise à jour », DFWGHub interroge `https://api.github.com/repos/<dépôt>/releases/latest` en HTTPS (WinHTTP, proxy système). Un point coloré apparaît à côté de « Mises à jour » quand une version plus récente est publiée ; les notes de version sont affichées (2 000 premiers caractères).
- **Installation** : « Installer la version X » télécharge la pièce jointe `DFWGHub-…-portable.exe` dans `%TEMP%`, vérifie sa taille et son en-tête exécutable, renomme l'exécutable courant en `DFWGHub.exe.old`, copie le nouveau, le relance puis ferme la fenêtre. DFWGHub passe alors par le même arrêt propre que « Quitter » (la souris est rendue à son firmware) et l'ancien fichier est supprimé au démarrage suivant.

Limites : réservé à Windows ; l'installateur NSIS n'est pas utilisé par la mise à jour (le portable remplace le binaire là où il se trouve) ; aucune signature n'est vérifiée au-delà du HTTPS ; un dépôt sans release ou sans pièce jointe portable affiche un message clair (par exemple « HTTP 404 »).
## Démarrage rapide

Prérequis : Rust (stable) et, sous Windows, les outils de compilation MSVC.

```powershell
# mode démo (périphérique simulé, aucun matériel requis) — interface graphique
cargo run --release -p dfwghub -- --demo

# matériel réel
cargo run --release -p dfwghub

# binaire seul
.\target\release\DFWGHub.exe --demo
```

Quelques commandes (ajouter `--demo` avant la sous-commande pour le simulateur) :

```powershell
DFWGHub devices                         # périphériques HID++ 2.0 détectés
DFWGHub info                            # état complet, lecture seule
DFWGHub dpi 1600                        # règle le DPI
DFWGHub rate 1000                       # taux de rapport
DFWGHub smartshift --mode ratchet       # smart, free ou ratchet (si le matériel l'accepte)
DFWGHub onboard --profile 1             # active un profil embarqué ; --host pour revenir au mode logiciel
DFWGHub battery
DFWGHub rgb --color 0066FF              # expérimental ; --release pour rendre la main au firmware
DFWGHub buttons                         # 11 boutons, CID et capacité de remap
DFWGHub config --path                   # chemin de la configuration
DFWGHub profile list
DFWGHub profile set Jeu --app game.exe --dpi 800 --rate 1000 --smartshift ratchet
DFWGHub profile apply Jeu
DFWGHub profile auto --exe game.exe --dry-run
DFWGHub macro add combo --name "Combo" --steps "down:CTRL; tap:C; up:CTRL; wait:100"
DFWGHub macro run combo --delay-secs 3
DFWGHub run                             # surveillance sans GUI : hook souris + bascule par application
```

Toutes les commandes de lecture acceptent `--json`.

## Configuration

- Fichier : `%APPDATA%\DFWGHub\config.json` (sous Linux/macOS : `$XDG_CONFIG_HOME/DFWGHub/config.json` ou `~/.config/DFWGHub/config.json`).
- Contient : profils (nom, application associée, DPI, taux, SmartShift, liaisons de boutons par CID), macros, réglages par périphérique (paliers DPI, couleur RGB), profil actif, `routing_enabled`, `auto_switch`, et éventuellement `update_repo` (« propriétaire/dépôt » GitHub des releases, enregistré depuis l'onglet Mises à jour).
- Un fichier absent ou illisible retombe sur les valeurs par défaut, avec le routage désactivé.
- **Ancienne configuration** : si `%APPDATA%\DFWGHub\config.json` n'existe pas encore, DFWGHub lit `%APPDATA%\ghub-lite\config.json` (nom précédent de l'application) pour ne pas perdre profils, macros et liaisons ; le premier enregistrement écrit dans le nouvel emplacement.

## Limites connues

- **Parcours physique final** : les 11 emplacements et le hook ont été vérifiés sur la vraie souris lors des captures, et le remap complet est couvert par un test automatisé sur simulateur ; un essai complet avec l'application finale, tous boutons pressés à la main, reste à faire.
- **SmartShift** : lecture seule sur le G502 X PLUS (l'écriture n'est pas acceptée par le firmware de ce modèle).
- **Éclairage RGB** : expérimental, séquence non observée en vrai.
- **Macros** : exécutées par envoi de touches synthétiques, non validées avec l'application réelle.
- **Mémoire embarquée** : lecture, mode hôte et activation de profil uniquement — aucune écriture de profil ni de mappage dans la mémoire de la souris.
- **Démarrage automatique** : non activé par défaut ; l'installateur propose l'option « Lancer au démarrage de session » (raccourci dans `shell:startup`), que l'on peut aussi ajouter à la main avec le build portable.
- **Windows uniquement** pour le hook souris, la zone de notification, l'injection de touches et la mise à jour intégrée ; ailleurs, la CLI de lecture/écriture HID++ compile, mais le remap universel n'est pas disponible.
- **Ligne de commande** : `DFWGHub.exe` étant une application fenêtrée, une sous-commande lancée dans une console interactive rend la main immédiatement ; sa sortie arrive juste après. Dans un pipe ou une redirection (`DFWGHub --version | Out-String`), elle est bien capturée.
- **Mise à jour intégrée** : aucune signature n'est vérifiée au-delà du HTTPS ; l'installateur NSIS n'est pas utilisé (le portable remplace le binaire courant) ; le cycle complet téléchargement → remplacement → redémarrage reste à valider sur une release réellement publiée, le dépôt GitHub n'étant pas encore poussé.
- **Veille profonde** : après environ 3 minutes d'inactivité, la souris ne répond plus jusqu'à ce qu'on la réveille ; les commandes échouent alors avec « aucun périphérique HID++ 2.0 détecté ».
- **Autres périphériques** : seul le G502 X PLUS a été testé ; les fonctions absentes sont simplement masquées ou signalées.

## Intégration continue et releases

Le workflow [`.github/workflows/release.yml`](.github/workflows/release.yml) tourne à **chaque push** (et manuellement via *Run workflow*) sur `windows-latest` :

1. lit la version en tête de `Cargo.toml` et forme l'identifiant `<version>-build.<numéro de run>` ;
2. compile `DFWGHub.exe` en release (`cargo build --release --locked -p dfwghub`), avec cache Cargo, en intégrant l'identifiant de build via `DFWGHUB_BUILD_ID` (c'est lui que la mise à jour intégrée compare) ;
3. construit l'installateur NSIS (`installer/DFWGHub.nsi`) et prépare le portable ;
4. téléverse les deux fichiers comme artefacts du workflow ;
5. sur `main` (ou `master`) et en lancement manuel, publie une **release GitHub** avec le tag `v<version>-build.<N>` et les deux fichiers en pièces jointes.

Les pushs sur une autre branche compilent et produisent seulement les artefacts, sans publier de release. Chaque release publiée alimente la mise à jour intégrée de l'application (voir [Mises à jour intégrées](#mises-à-jour-intégrées)) ; la pièce jointe utilisée est l'exécutable portable, l'installateur NSIS restant destiné à la première installation ou à une réinstallation complète. Pour changer de version, modifier `version` dans `Cargo.toml` ; chaque build reste publié séparément grâce au numéro de run. L'installateur se compile aussi à la main : `makensis /DVERSION=0.1.0 installer\DFWGHub.nsi` (depuis la racine, après un build release ; le dossier `dist/` doit exister).

## Analyse REA de G HUB (`research/`)

Avant d'écrire du code, le fonctionnement de G HUB a été inspecté avec REA (analyse statique, sans exécuter le bundle) :

- `research/ghub-app-summary.json` : synthèse de l'analyse de `C:\Program Files\LGHUB\resources\app.asar` (archive Electron lue comme texte inerte ; 130 fichiers inventoriés, 5 fichiers JavaScript analysés en profondeur, 207 constats). Conclusion : le front de G HUB est une application Electron/JavaScript, et les échanges matériels ne sont pas faits en JavaScript clair dans ce bundle — ils passent par les composants natifs de Logitech. La couverture sémantique de l'analyse est partielle (limites détaillées dans le fichier).
- `research/ghub-app-evidence.json` : preuves complètes (78 Mo) pour qui veut rejouer l'analyse.
- `research/refs/` : extraits de **Solaar** (projet tiers, licence GPL-2.0) consultés comme documentation du protocole HID++ 2.0 (0x8071 RGB, 0x8110, SmartShift…) ; aucun code n'en est repris.

C'est ce qui a guidé le choix de DFWGHub : parler HID++ 2.0 directement depuis un binaire Rust natif, sans embarquer de navigateur.

## Structure du projet

```
.github/workflows/
  release.yml          compilation Windows, installateur, portable et release GitHub
crates/
  logi-hid/            bibliothèque HID++ 2.0 (transport hidapi, fonctions, simulateur, 27 tests)
  dfwghub/             application DFWGHub
    build.rs           icône, informations de version et identifiant de build (DFWGHUB_BUILD_ID) intégrés dans DFWGHub.exe (Windows)
    src/main.rs        point d'entrée (CLI ou GUI)
    src/commands.rs    sous-commandes CLI
    src/engine.rs      moteur : découverte, profils, remap universel, arrêt propre
    src/platform.rs    hook souris Windows, injection, fenêtre au premier plan
    src/tray.rs        icône (pastille de batterie), info-bulle et menu de la zone de notification
    src/slots.rs       table canonique des 11 boutons
    src/model.rs       configuration, profils, macros, liaisons
    src/devops.rs      accès périphériques, aperçus
    src/update.rs      mise à jour intégrée : API GitHub (WinHTTP), téléchargement, remplacement, nettoyage
    src/gui/           interface GPUI (onglets, thème, widgets)
      updates.rs       onglet « Mises à jour »
    assets/            rendus officiels G502 X PLUS, icônes (dfwghub.ico, tray_icon.bin)
installer/
  DFWGHub.nsi          script NSIS de l'installateur
artifacts/             captures de l'interface
research/              sorties REA et références Solaar (le bundle de preuves de 78 Mo n'est pas versionné)
LICENSE                licence MIT
```

Tests : `cargo test -q -p logi-hid` (27) et `cargo test -q -p dfwghub` (29, dont 3 ignorés par défaut : `dump_badge_previews` pour les aperçus de pastilles et `network_*` pour de vrais appels à l'API GitHub, à lancer avec `-- --ignored`). Build release : `cargo build --release -p dfwghub` (profil `opt-level = "s"`, LTO fine, `strip`), avec `DFWGHUB_BUILD_ID=0.1.0-build.N` pour un build de type CI.

Exemple de sonde matérielle en lecture seule : `cargo run -p logi-hid --example probe`.

## Attributions et licences

- **DFWGHub** : licence MIT (voir [`LICENSE`](LICENSE)).
- **Présentation** : inspirée d'**[OpenLogi](https://github.com/AprilNEA/OpenLogi)** d'AprilNEA (MIT OR Apache-2.0) — palette et thèmes clair/sombre adaptés, mise en page des onglets et de l'onglet Boutons d'après OpenLogi et les captures de G HUB.
- **[gpui-kit](https://github.com/longbridge/gpui-kit)** v0.8.1 (Apache-2.0) : composants et ouverture de fenêtre.
- **[GPUI](https://github.com/zed-industries/zed)** (`gpui-pre` 0.3.10, Apache-2.0, Zed Industries) : moteur d'interface.
- **Rendus du G502 X PLUS** : images officielles Logitech, © Logitech. Logitech, G HUB et G502 X PLUS sont des marques de Logitech Europe S.A. ou de ses filiales ; DFWGHub est un projet indépendant, sans affiliation avec Logitech.
- **Solaar** : extraits de référence dans `research/refs/`, © leurs auteurs, GPL-2.0 — documentation uniquement, non liés au binaire.
- **REA** : sorties d'analyse dans `research/`, utilisées comme référence de conception.
