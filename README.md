# DFWGHub

![Licence MIT](https://img.shields.io/badge/licence-MIT-22c55e) ![Windows](https://img.shields.io/badge/plateforme-Windows-0ea5e9) ![Rust stable](https://img.shields.io/badge/Rust-stable-f97316) ![95 tests](https://img.shields.io/badge/tests-95%20(92%20par%20d%C3%A9faut)-3b82f6) ![Sans Electron](https://img.shields.io/badge/Electron-0-111827)

**Le remplaçant léger de Logitech G HUB pour votre G502 X PLUS.** Un seul exécutable natif en Rust, une interface GPUI, une CLI complète et le protocole HID++ 2.0 piloté directement — sans Electron, sans compte Logitech, sans fenêtre de console.

![DFWGHub en chiffres : 21,0 Mo, environ 3 Mo en zone de notification, 11 boutons sur 11 remappables, 0 Electron, environ 100 fois plus léger que G HUB](artifacts/infographie-chiffres.svg)

*Installation, prise en main et tour de l'interface : [Installation](#installation) · [Prise en main](#prise-en-main) · [Tour de l'interface](#tour-de-linterface) · [API RGB locale](#api-rgb-locale-agents-ia-builds-scripts). Pour les développeurs : [Sous le capot](#sous-le-capot) · [CLI](#ligne-de-commande-cli) · [Compilation, tests et CI](#compilation-tests-et-ci) · [Limites](#état-de-vérification-et-limites).*

## En bref

- **Un seul binaire** : `DFWGHub.exe` release = **21,0 Mo** (22 014 464 octets), contre **≈ 2,1 Go** pour G HUB sur le poste de mesure (648 Mo dans `C:\Program Files\LGHUB` + 1,5 Go de données dans `C:\ProgramData\LGHUB`).
- **Léger en mémoire** : environ **3 Mo de mémoire de travail** fenêtre fermée dans la zone de notification (le rendu GPUI est détruit), ~28–30 Mo après réouverture et ~68 Mo au tout premier lancement (working set ; la mémoire privée compte les ressources DirectX/GPUI partagées).
- **Tout est natif** : rendu **GPUI**, bibliothèque **HID++ 2.0** maison (`crates/logi-hid`), aucune dépendance Electron/Chromium.
- **Les 11 boutons du G502 X PLUS sont remappables** : clics, palettes G4/G5, pavé G (DPI Shift maintenu), inclinaisons, G9/G8/G7 — via le **remap universel hybride** (canal HID direct ou espion 0x8110), couche secondaire **G-Shift**, gestes **Multi-action** (appui court / maintien / double-appui sans latence si aucun double-appui), sélecteur de touches en 1 clic par catégories (8 catégories + alias FR + **capture en 1 coup**), liaison **Lancer une app** (`Parcourir…` natif) et macros étendues (11 types d'étapes, modes **Une fois / Maintenu / Bascule**, **enregistreur clavier/souris en direct** à hooks temporaires).
- **API RGB locale & automatisations intelligentes** : serveur HTTP/1.1 local (`http://127.0.0.1:27150`) et CLI `DFWGHub signal ...`, **voyant micro coupé (WASAPI)** opt-in, **flash LED de palier DPI** (couleur par palier), **LIGHTSYNC par profil**, **alertes LED batterie** (≤ 15 % rouge, 100 % charge vert), **minuteur Pomodoro** (`25/5`, `50/10`), **raccourcis globaux Windows** (`RegisterHotKey`, 0 % CPU) et extrait **Hook Claude Code (`settings.json`)**.
- **Profils 100 % complets & sélecteur global** : chaque profil embarque DPI, **paliers G8/G7 + couleurs + cyclage/butée + flash LED**, taux de rapport, SmartShift, LIGHTSYNC, boutons **Primaire + G-Shift** et macros ; le **sélecteur déroulant dans la barre de navigation** permet de basculer à tout moment avec **enregistrement automatique** de chaque modification dans le profil actif.
- **Profils & télémétrie sobres** : bascule par application **et titre de fenêtre** (sous-chaîne, priorité `app+titre > titre > app > défaut`), **import/export JSON portable** (profils + macros sans collision), **estimation d'autonomie + mini-graphe batterie** (120 échantillons) et **testeur Hz & clics en direct** opt-in (0 % CPU hors test).
- **Les 7 onglets couvrent tout** : Périphériques, Capteurs, Boutons & macros, Éclairage LIGHTSYNC, Profils & applications, Journal, Mises à jour.
- **Zone de notification** : fermer la fenêtre laisse le moteur et les remappings actifs ; l'icône affiche la **batterie en direct** et son menu permet d'ouvrir, mettre en pause ou quitter proprement.
- **Mise à jour intégrée** : l'onglet Mises à jour interroge GitHub Releases, télécharge le portable et redémarre sur la nouvelle version.
- **Vérifiable sans matériel** : mode `--demo` (périphérique simulé) pour l'interface, la CLI et les tests.

## Installation

Dépôt : **[github.com/DualsFWShield/DFWGHUB](https://github.com/DualsFWShield/DFWGHUB)** — les fichiers sont publiés dans l'onglet **Releases**.

| Format | Fichier | Pour qui ? |
|---|---|---|
| **Installateur** (recommandé) | `DFWGHub-Setup-<version>-build.<N>.exe` | Installation par utilisateur dans `%LOCALAPPDATA%\Programs\DFWGHub`, **sans droits administrateur**. Raccourci Bureau (coché), « Lancer au démarrage de session » (décoché), entrée dans Applications et désinstalleur. La désinstallation **conserve** la configuration. |
| **Portable** | `DFWGHub-<version>-build.<N>-portable.exe` | Un seul fichier à lancer où vous voulez ; crée sa configuration dans `%APPDATA%\DFWGHub\config.json`. |

> **Premier lancement** : le binaire n'étant pas signé, Windows SmartScreen peut afficher un avertissement. Cliquez sur **Informations complémentaires → Exécuter quand même**. Une fois lancé, DFWGHub vit aussi dans la zone de notification (icône près de l'horloge ; sous Windows 11, dépliez le tiroir « icônes cachées » pour l'épingler).

Une fois installé, plus besoin de retélécharger l'installateur : **l'onglet Mises à jour** remplace le binaire par la dernière version publiée (voir [Mises à jour intégrées](#mises-à-jour-intégrées)).

**Désinstaller** : Paramètres Windows → Applications → DFWGHub → Désinstaller (ou le raccourci « Désinstaller DFWGHub »). L'installateur et le désinstalleur arrêtent proprement une instance active avant d'agir ; vos profils, macros et liaisons restent dans `%APPDATA%\DFWGHub`.

## Prise en main

1. **Lancer DFWGHub** (ou `DFWGHub.exe --demo` pour explorer avec une souris simulée) — la fenêtre s'ouvre sur l'onglet **Périphériques** : identité, firmware, batterie, fonctions HID++ et profils embarqués.
2. **Capteurs** : réglez les DPI, le taux de rapport mémorisé et réappliqué automatiquement (125 à 8000 Hz selon le matériel), les paliers G8/G7 (mode cyclique ou butée min/max, couleur par palier + **Flash LED**), SmartShift et le **testeur Hz & clics en direct** opt-in (0 % CPU à l'arrêt).
3. **Boutons & macros** : activez l'interrupteur **Remappings**, basculez entre les couches **Normal** et **G-Shift**, cliquez un point du schéma, puis choisissez l'action (défaut natif, désactivé, touche/raccourci avec 8 catégories + alias FR + **Capturer…**, macro, lancer une app avec **Parcourir…**, **G-Shift**, **Multi-action** court/long/double-appui, palier DPI suivant, bascule SmartShift, profil suivant). L'onglet **Macros** propose 11 types d'étapes, les modes **Une fois / Maintenu / Bascule**, un **enregistreur en direct** (clavier + souris) et l'import/export JSON.
4. **Éclairage** : Préréglages (8 effets), Freestyle (8 LEDs à la main), Animations (6 effets logiciels) ou **API & Signaux** (serveur HTTP local, automatisations opt-in micro WASAPI / alertes batterie / Pomodoro `25/5` et `50/10` / raccourcis globaux `RegisterHotKey`, tests en 1 clic, extraits CLI/PowerShell/Hook Claude Code copiables, bandeau `Signal actif`) — avec aperçu de la G502 X PLUS.
5. **Profils & applications** : créez des profils par application et/ou **titre de fenêtre**, activez la bascule automatique, choisissez les réglages matériels et l'**éclairage LIGHTSYNC par profil** à appliquer, et exportez/importez votre bundle JSON (profils + macros).

Fermer la fenêtre par la croix **ne quitte pas** DFWGHub : le moteur, les remappings et l'icône restent actifs. Pour arrêter complètement, clic droit sur l'icône → **Quitter**.

## Tour de l'interface

Capture principale — **Boutons & macros**, remap universel actif :

![DFWGHub, onglet Boutons & macros : les 11 boutons du G502 X PLUS sont remappables, remap universel actif](artifacts/dfwghub-boutons.png)

| Onglet | Ce qu'on y fait |
|---|---|
| ![Périphériques](artifacts/dfwghub-peripheriques.png) **Périphériques** | Identité, liaison, firmware, batterie avec **estimation d'autonomie et mini-graphe** (tampon circulaire 120 points), 13 fonctions HID++ 2.0, profils embarqués (lire, repasser en mode hôte, activer un profil). |
| ![Capteurs & molette](artifacts/dfwghub-capteurs.png) **Capteurs & molette** | Sensibilité DPI (100–25600 selon le capteur), valeur exacte et raccourcis, paliers G8/G7 (cyclage ou butée min/max `dpi_cycle`, couleur par palier + **Flash LED**), taux de rapport mémorisé et réappliqué, SmartShift, et **testeur Hz & clics en direct** opt-in (0 % CPU en veille). |
| ![Éclairage LIGHTSYNC](artifacts/dfwghub-eclairage.png) **Éclairage LIGHTSYNC** | Préréglages (8 effets), Freestyle 8 LEDs, Animations (6 effets), verrouillage/désactivation auto avec Éclairage dynamique Windows, onglet **API & Signaux** (automatisations WASAPI micro coupé, alertes batterie LED, Pomodoro `25/5` & `50/10`, raccourci global `RegisterHotKey`, extraits CLI/PowerShell/Hook Claude Code) et bandeau persistant `Signal actif`. |
| ![Profils & applications](artifacts/dfwghub-profils.png) **Profils & applications** | Bascule automatique par application et/ou **titre de fenêtre** (`app+titre > titre > app > défaut`), création/suppression, réglages forcés (DPI, taux, SmartShift, **LIGHTSYNC par profil**), liaisons Normal/G-Shift, **import/export JSON portable** (profils + macros). |
| ![Journal](artifacts/dfwghub-journal.png) **Journal** | Les 400 derniers événements du moteur, filtrables par niveau (OK, Info, Avert., Erreur). |
| ![Mises à jour](artifacts/dfwghub-mises-a-jour.png) **Mises à jour** | Version installée et identifiant de build, dépôt GitHub surveillé, recherche de release, notes de version, installation du portable et redémarrage. |

*Captures prises en mode démo (`--demo`, périphérique simulé) avec un build local : l'onglet Mises à jour affiche donc « build local » et propose la dernière release publiée.*

## API RGB locale (agents IA, builds, scripts)

DFWGHub expose une API HTTP/1.1 JSON **uniquement en loopback** (`http://127.0.0.1:27150` par défaut, zéro dépendance externe) afin que d'autres applications, scripts de build ou agents IA pilotent temporairement le RGB de la souris.

- **Priorité & restauration automatique** : les signaux externes forment une couche prioritaire (par `priority`, puis le plus récent) qui met en pause l'animation normale ; à l'expiration (`duration_ms`) ou à l'effacement, DFWGHub **restaure automatiquement** l'éclairage habituel.
- **Authentification optionnelle** : si `rgb_api_token` est défini dans `config.json`, chaque requête doit envoyer `Authorization: Bearer <jeton>` ou `X-DFWGHub-Token: <jeton>` (HTTP `401` sinon).
- **Contrôle dans l'interface** : onglet **Éclairage → API & Signaux** (activation/désactivation, port rechargé à chaud, état d'écoute, automatisations intelligentes opt-in : voyant micro coupé Windows/WASAPI couplable à l'action **Basculer micro** dans Boutons, alertes batterie LED, minuteur Pomodoro `25/5` ou `50/10`, raccourci global `RegisterHotKey` sans polling, gestion des **préréglages personnalisés**, boutons de test en 1 clic, extraits copiables dont **Hook Claude Code `settings.json`**, et bandeau persistant `Signal actif`).
- **Intégration agents IA (`SKILL.md`)** : un skill prêt à l'emploi est fourni sur GitHub : [`.agents/skills/dfwghub-rgb/SKILL.md`](https://github.com/DualsFWShield/DFWGHUB/blob/main/.agents/skills/dfwghub-rgb/SKILL.md) (découverte via `/api/v1/rgb/capabilities`, table événement → signal, signaux libres et création de préréglages).

### Skill IA (installation en 1 prompt)

Copiez-collez ce prompt dans Antigravity, Claude Code, Codex ou Cursor pour installer automatiquement le skill depuis [`DualsFWShield/DFWGHUB`](https://github.com/DualsFWShield/DFWGHUB/blob/main/.agents/skills/dfwghub-rgb/SKILL.md) :

```text
Installe le skill DFWGHub RGB depuis https://raw.githubusercontent.com/DualsFWShield/DFWGHUB/main/.agents/skills/dfwghub-rgb/SKILL.md dans mon dossier de skills global (~/.agents/skills/dfwghub-rgb/SKILL.md), vérifie que l'API locale http://127.0.0.1:27150/api/v1/rgb/capabilities répond, et utilise désormais ce skill pour signaler sur ma souris quand tu as besoin de moi ou quand une tâche est terminée.
```

Ou en une ligne PowerShell :

```powershell
New-Item -ItemType Directory -Force "$HOME\.agents\skills\dfwghub-rgb" | Out-Null; Invoke-WebRequest "https://raw.githubusercontent.com/DualsFWShield/DFWGHUB/main/.agents/skills/dfwghub-rgb/SKILL.md" -OutFile "$HOME\.agents\skills\dfwghub-rgb\SKILL.md"
```

| Méthode & route | Rôle |
|---|---|
| `GET /api/v1/status` | État du serveur, profil actif, signal actif et périphériques détectés. |
| `GET /api/v1/rgb/capabilities` | Manifeste de découverte pour agents IA (préréglages intégrés et personnalisés avec descriptions, effets, formats de couleur, routes et authentification). |
| `GET /api/v1/rgb/presets` | Liste des préréglages intégrés et personnalisés (`builtin: true/false`, `description`). |
| `POST /api/v1/rgb/presets` | Crée ou met à jour un préréglage personnalisé persistant (enregistré dans `config.json`). |
| `DELETE /api/v1/rgb/presets/<nom>` | Supprime un préréglage personnalisé. |
| `POST /api/v1/rgb/preset/<nom>` | Active un préréglage intégré ou personnalisé (corps JSON optionnel pour surcharger `label`, `source`, `duration_ms`, `brightness`, `speed_ms`, `priority`). |
| `POST /api/v1/rgb/signal` | Envoie un signal personnalisé (`effect` : `solid`, `blink`, `flash`, `pulse`, `wave`, `progress` ; `color` par nom FR/EN, `#RRGGBB` ou `[r,g,b]`). |
| `POST /api/v1/rgb/leds` | Pilote directement les 8 LEDs (`"leds": [[r,g,b], ...]`). |
| `DELETE /api/v1/rgb/signal[/<id>]` | Efface un signal précis ou tous les signaux actifs et restaure l'éclairage normal. |
| `POST /api/v1/rgb/clear` | Équivalent `POST` (corps optionnel `{"id":"..."}`). |

```powershell
# Agents IA / notifications via la CLI
DFWGHub signal attention --label "Agent bloqué"
DFWGHub signal done --label "Tâche terminée"
DFWGHub signal custom --color "#FF3300" --effect blink --speed-ms 350 --duration-ms 8000
DFWGHub signal status
DFWGHub signal clear

# Build Cargo / script PowerShell
cargo build; if ($LASTEXITCODE -eq 0) { DFWGHub signal build_ok } else { DFWGHub signal build_fail }

# Appel HTTP direct
Invoke-RestMethod -Method Post -Uri http://127.0.0.1:27150/api/v1/rgb/signal `
  -ContentType 'application/json' `
  -Body '{"color":"red","effect":"blink","label":"Action requise","duration_ms":10000}'
```

## Zone de notification

- **Fermer la fenêtre** détruit le rendu GPUI et libère la mémoire (working set ≈ 3 Mo) ; le processus, le moteur, les remappings et l'icône restent actifs. Un clic gauche rouvre la fenêtre dans son dernier état (onglet, appareil, profil, position).
- **Batterie en direct sur l'icône** : pastille arrondie avec le pourcentage en blanc — verte en charge, rouge ≤ 15 %, ambre ≤ 30 %, bleue au-delà. Relecture toutes les 20 s ; le dernier pourcentage connu reste affiché si la souris est en veille. L'info-bulle indique la batterie et l'état des remappings.
- **Menu (clic droit)** : Ouvrir DFWGHub, Mettre les remappings en pause / Reprendre, Quitter.
- **Quitter** réécrit le mappage usine, restaure le mode d'origine de la souris et relâche les touches maintenues avant de fermer le processus (attente bornée à 6 s si la souris ne répond plus).

## Mises à jour intégrées

- **Dépôt** : par défaut `DualsFWShield/DFWGHUB` (constante `DEFAULT_UPDATE_REPO`), surchargeable par la variable `DFWGHUB_UPDATE_REPO` ou par le champ « Dépôt GitHub des releases » de l'onglet (enregistré dans `update_repo`).
- **Version** : chaque build CI porte un identifiant `<version>-build.<N>` intégré au binaire (`DFWGHUB_BUILD_ID`) ; la comparaison version puis numéro de build ne rétrograde jamais. Un build local sans identifiant est antérieur au premier build CI de la même version.
- **Recherche** : au démarrage et à la demande, appel HTTPS à l'API GitHub (WinHTTP, proxy système). Un point coloré apparaît à côté de « Mises à jour » quand une release plus récente existe ; les notes sont affichées (2 000 premiers caractères).
- **Installation** : téléchargement de la pièce jointe `DFWGHub-…-portable.exe` dans `%TEMP%`, contrôle de la taille et de l'en-tête exécutable, renommage de l'exécutable courant en `.exe.old` (ou `.exe.old.<pid>` si ce nom est verrouillé), copie, relance avec `--wait-pid` puis arrêt propre (la souris est rendue au firmware). L'ancien fichier `.old*` est supprimé au démarrage suivant.

Limites : Windows uniquement ; l'installateur NSIS n'est pas utilisé par la mise à jour (le portable remplace le binaire sur place) ; aucune signature au-delà du HTTPS ; un dépôt sans release ou sans portable affiche un message clair (ex. « HTTP 404 »).

## Sous le capot

![Architecture de DFWGHub : trois façades (GPUI, CLI, zone de notification) au-dessus du moteur, de la bibliothèque logi-hid et du périphérique](artifacts/infographie-architecture.svg)

Le projet tient en deux crates :

- **`crates/logi-hid`** — bibliothèque réutilisable : transport hidapi (LIGHTSPEED, USB, Bluetooth), protocole HID++ 2.0 (découverte, fonctions, erreurs), modèle de données et **simulateur** utilisé par `--demo` et les tests (29 tests).
- **`crates/dfwghub`** — application : moteur (profils, bascule par application, remap universel, macros, boucle RGB temps réel, journal), interface GPUI 7 onglets, CLI `clap`, icône de notification GDI, intégration Windows (SendInput, hook de secours, UIPI, tâche planifiée admin, DWM), mise à jour WinHTTP et installateur NSIS.

### Remap universel hybride

![Remap universel hybride : défaut natif vers canal HID direct, bouton remappé muet puis espion 0x8110, boutons sans HID standard toujours suivis par l'espion](artifacts/infographie-remap.svg)

Un bouton n'est réellement remappable que si DFWGHub peut à la fois **voir son appui** et **empêcher Windows de réagir en parallèle**. HID++ 2.0 le permet avec la fonction **0x8110 (Mouse Button Spy)** : la souris passe en mode hôte, le mappage choisit le canal HID émis par chaque emplacement (0 = muet) et l'espion notifie les appuis. Le plan est recalculé à chaud à chaque changement de profil ou de liaison :

- **Défaut natif + bouton HID standard** (G1–G4, G6) → canal HID direct 1–5 : Windows et les jeux reçoivent l'entrée matérielle telle quelle, **sans hook ni réinjection** ;
- **Bouton remappé** → firmware muet (canal 0) : l'espion signale l'appui, le moteur exécute la liaison (touche, macro, désactivé, action) ;
- **Sans HID standard** (pavé G / DPI Shift, inclinaisons, G9, G8, G7) → toujours via l'espion ; en défaut, le moteur rejoue l'action native.

<details>
<summary><b>Table des 11 emplacements (G502 X PLUS)</b></summary>

| # | Emplacement | CID HID++ | En défaut natif | Si remappé |
|---|---|---|---|---|
| 1 | Clic gauche | `0050` | Canal HID direct 1 | Muet + espion |
| 2 | Clic droit | `0051` | Canal HID direct 2 | Muet + espion |
| 3 | Clic molette | `0052` | Canal HID direct 3 | Muet + espion |
| 4 | Palette arrière (G4) | `0053` | Canal HID direct 4 (X1 / retour) | Muet + espion |
| 5 | Pavé G (repose-pouce) | `00C3` | Muet + espion (DPI Shift maintenu) | Muet + espion |
| 6 | Palette avant (G5) | `0056` | Canal HID direct 5 (X2 / avancer) | Muet + espion |
| 7 | Inclinaison gauche | `005B` | Muet + espion (molette horizontale −120) | Muet + espion |
| 8 | Inclinaison droite | `005D` | Muet + espion (molette horizontale +120) | Muet + espion |
| 9 | G9 (sous la molette) | `00C4` | Muet + espion (profil suivant) | Muet + espion |
| 10 | G8 (haut, près du clic gauche) | `00C5` | Muet + espion (palier DPI suivant) | Muet + espion |
| 11 | G7 (bas, près du clic gauche) | `00C6` | Muet + espion (palier DPI précédent) | Muet + espion |

**DPI Shift** : tant que le pavé G est tenu, le DPI passe au palier le plus bas configuré (ou 400 DPI à défaut), puis revient au relâchement. Le petit bouton rond au-dessus du G9 ne fait pas partie des 11 emplacements. Le mappage usine du profil embarqué 1 reste dans la souris : DFWGHub n'écrit **jamais** en mémoire embarquée.

</details>

**Applications élevées (UIPI)** : Windows refuse les entrées réinjectées (SendInput) vers une application plus élevée que DFWGHub (ex. un outil lancé en administrateur). Tant qu'elle a le focus, le remap est suspendu et la souris est rendue au firmware ; il reprend automatiquement ensuite. Le bouton **Mode admin** relance DFWGHub via UAC et configure aussi le démarrage administrateur ; l'interrupteur **Admin au démarrage** enregistre une tâche planifiée `DFWGHub` (HighestAvailable, à l'ouverture de session, sans UAC répétée).

**Valorant / anti-triche** : DFWGHub minimise les entrées synthétiques (aucune réinjection pour les boutons non remappés, hook laissé passant pendant le remap universel). Un bouton remappé vers une touche reste un envoi SendInput, comme avec G HUB ; aucun risque de bannissement ne peut être garanti et Vanguard n'a pas pu être testé ici.

### Ligne de commande (CLI)

`DFWGHub.exe` est une application fenêtrée (sous-système GUI) : une sous-commande lancée dans une console interactive rend la main immédiatement et affiche sa sortie juste après ; dans un pipe ou une redirection, la sortie est bien capturée. Options globales : `--demo` (périphérique simulé), `--device <index>`, `--minimized`. Toutes les commandes de lecture acceptent `--json`.

| Commande | Rôle |
|---|---|
| `devices` | Liste les périphériques HID++ 2.0 détectés. |
| `info` | État complet en lecture seule (identité, batterie, DPI, taux, SmartShift, RGB, profils embarqués, fonctions). |
| `dpi [valeur]` | Lit ou règle la sensibilité DPI. |
| `rate [hz]` | Lit ou règle le taux de rapport (125 à 8000 Hz selon le matériel). |
| `smartshift [--mode smart\|free\|ratchet] [--threshold 1..100]` | Lit ou règle SmartShift lorsque le firmware l'accepte. |
| `onboard [--profile N \| --host]` | Lit les profils embarqués, repasse en mode hôte ou active un profil. |
| `battery` | État de la batterie. |
| `rgb [--color HEX] [--zone N] [--led N] [--probe] [--release]` | Éclairage (0x8071/0x8081) ; `--release` rend la main au firmware. |
| `buttons` | Liste les 11 boutons, leurs CID et leur capacité de remap. |
| `config [--path] [--json]` | Affiche ou localise la configuration. |
| `profile list\|set\|remove\|apply\|auto` | Gère les profils logiques et la bascule par application. |
| `macro list\|add\|remove\|run` | Gère et exécute les macros (étapes `tap:`, `down:`, `up:`, `wait:`, `text:`, `shortcut:`, `app:`, `url:`, `cmd:`, `click:`, `scroll:`). |
| `signal <préréglage\|custom\|clear\|status>` | Envoie un signal RGB à l'instance DFWGHub active via l'API locale (`attention`, `done`, `working`, `build_ok`, `build_fail`, `warning`, `notify`, `custom`, `clear`, `status`). |
| `run` | Surveillance sans GUI : remap des boutons, bascule par application et API RGB locale si activée (Ctrl+C rend la souris). |
| `gui` | Interface graphique (comportement par défaut sans sous-commande). |

```powershell
# Mode démo (aucun matériel requis) — interface graphique
cargo run --release -p dfwghub -- --demo

# Matériel réel
cargo run --release -p dfwghub
.\target\release\DFWGHub.exe --demo

# Quelques commandes (placer --demo avant la sous-commande pour le simulateur)
DFWGHub devices
DFWGHub info --json
DFWGHub dpi 1600
DFWGHub rate 1000
DFWGHub smartshift --mode ratchet
DFWGHub onboard --profile 1          # --host pour revenir au mode logiciel
DFWGHub battery
DFWGHub rgb --color 0066FF           # --release pour rendre la main au firmware
DFWGHub signal attention --label "Agent bloqué"
DFWGHub signal build_ok              # ou build_fail / custom / clear / status
DFWGHub buttons
DFWGHub config --path
DFWGHub profile list
DFWGHub profile set Jeu --app game.exe --dpi 800 --rate 1000 --smartshift ratchet
DFWGHub profile apply Jeu
DFWGHub profile auto --exe game.exe --dry-run
DFWGHub macro add combo --name "Combo" --steps "shortcut:Ctrl+Shift+C; wait:100; text:Café"
DFWGHub macro run combo --delay-secs 3
DFWGHub run
```

### Configuration

- **Fichier** : `%APPDATA%\DFWGHub\config.json` (Linux/macOS : `$XDG_CONFIG_HOME/DFWGHub/config.json` ou `~/.config/DFWGHub/config.json`).
- **Contenu** : `active_profile`, `auto_switch`, `routing_enabled`, `rgb_api_enabled` (défaut `true`), `rgb_api_port` (défaut `27150`), `rgb_api_token` (optionnel), `rgb_custom_presets`, `rgb_mic_mute_enabled`, `rgb_battery_alerts`, `global_hotkeys_enabled`, `hotkey_clear_signal`, `hotkey_next_profile`, `profiles` (application et `window_title` associés, DPI, taux, SmartShift, `rgb` par profil, `buttons` et `gshift_buttons` par CID), `macros` (`play_mode` : `once`/`while_held`/`toggle`), `devices` (paliers DPI, `dpi_stage_colors`, `dpi_flash_enabled`, `dpi_cycle`, taux mémorisé, réglage RGB complet) et éventuellement `update_repo`.
- **Robustesse** : fichier absent ou illisible → valeurs par défaut, routage désactivé. Si `%APPDATA%\DFWGHub\config.json` n'existe pas encore, l'ancien `%APPDATA%\ghub-lite\config.json` est lu pour ne rien perdre ; le premier enregistrement écrit au nouvel emplacement.

### Compilation, tests et CI

Prérequis : **Rust stable** et les outils de compilation **MSVC** (Visual Studio Build Tools) sous Windows ; **NSIS** pour l'installateur.

```powershell
cargo build --release --locked -p dfwghub       # binaire : target\release\DFWGHub.exe
cargo test -q -p logi-hid                       # 29 tests
cargo test -q -p dfwghub                        # 66 tests (3 ignorés par défaut)
cargo run -p logi-hid --example probe           # sonde matérielle en lecture seule
makensis /DVERSION=0.1.0 installer\DFWGHub.nsi  # installateur (après build release, dist\ existant)
```

Total : **95 tests**, dont **92 exécutés par défaut**. Les 3 ignorés sont `dump_badge_previews` (aperçus GDI de l'icône, à lancer avec `-- --ignored`) et deux tests réseau `network_*` qui interrogent réellement l'API GitHub. Un build de type CI définit `DFWGHUB_BUILD_ID=0.1.0-build.N` (intégré au binaire et comparé par la mise à jour).

Le workflow [`.github/workflows/release.yml`](.github/workflows/release.yml) s'exécute à **chaque push** et manuellement sur `windows-latest` :

1. lit la version de `Cargo.toml` et forme `<version>-build.<run_number>` ;
2. compile `DFWGHub.exe` en release avec cache Cargo, `DFWGHUB_BUILD_ID` et dépendances verrouillées (`--locked`) ;
3. prépare le portable `DFWGHub-<id>-portable.exe` et construit l'installateur NSIS `DFWGHub-Setup-<id>.exe` ;
4. téléverse les deux fichiers en artefacts du workflow ;
5. sur `main`/`master` ou lancement manuel, publie une **release GitHub** taguée `v<version>-build.<N>` avec les deux pièces jointes (les autres branches ne publient rien).

Chaque release alimente la mise à jour intégrée ; l'installateur NSIS sert à la première installation ou à une réinstallation complète. Pour changer de version, modifiez `version` dans `Cargo.toml` ; le numéro de run distingue chaque build.

### État de vérification et limites

Légende : ✅ vérifié sur matériel réel · 🟢 testé (simulateur/automatisé) · 🟡 partiel · ⚠️ limite connue.

| Domaine | État | Détails |
|---|---|---|
| HID++ 2.0 (découverte, fonctions, erreurs) | ✅ + 🟢 | 29 tests unitaires sur simulateur ; séquence de fonctions du G502 X PLUS lue en direct. |
| Identité, firmware, batterie | ✅ | Vérifié sur G502 X PLUS (batterie lue en sans-fil). |
| DPI, paliers, taux de rapport | ✅ | Lectures/écritures réelles (3200 DPI, 1000 Hz). |
| Profils embarqués | ✅ | Lecture, mode hôte, activation ; CRC contrôlés ; **aucune écriture** en mémoire embarquée. |
| SmartShift | 🟡 | Lecture seule sur G502 X PLUS : le firmware refuse l'écriture (l'interface l'indique). |
| Éclairage LIGHTSYNC (0x8071/0x8081) | ✅ + 🟢 | Ordre des 8 LEDs vérifié par caméra sur matériel réel ; 8 préréglages, Freestyle, 6 animations, échantillonneur d'écran et visualiseur audio couverts par tests ; la CLI garde la mention « expérimental ». |
| Remap universel (0x8110), G-Shift & Multi-action | 🟢 | Couche G-Shift, gestes court/maintien/double-appui (sans délai quand `double_tap` est absent) et plan direct/muet couverts par tests unitaires sur simulateur. **Validation physique des 11 boutons avec ce build non mesurée.** |
| Restauration à la sortie | ✅ + 🟢 | Mappage usine et mode relus après arrêt du moteur ; test automatisé dédié. |
| Applications élevées (UIPI), relance admin | 🟢 | Suspension du remap, reprise et relance `--wait-pid` testées sur simulateur. |
| Macros étendues & enregistreur live | 🟢 | 11 types d'étapes, modes `Once`/`WhileHeld`/`Toggle`, capture de touche en 1 coup, explorateur natif `comdlg32` et enregistreur clavier/souris à hooks temporaires ; validés en tests unitaires et aperçu `--demo`, **non mesurés sur souris/applications réelles**. |
| API RGB locale, signaux & automatisations | 🟢 | Serveur HTTP loopback, auth par jeton, priorité/restauration, micro coupé WASAPI (opt-in), flash LED palier DPI, alertes batterie LED, LIGHTSYNC par profil, Pomodoro `25/5`/`50/10`, raccourcis globaux `RegisterHotKey` et extrait Hook Claude Code ; vérifiés en tests unitaires et `--demo`, **rendu physique sur la souris non mesuré**. |
| Bascule par application & titre de fenêtre | 🟢 | Détection fenêtre (`exe` + titre) et priorité `app+titre > titre > app > défaut` couvertes par tests unitaires ; import/export JSON portable (`ProfileBundle`) couvert par test de non-collision. |
| Télémétrie batterie & testeur Hz/clics | 🟢 | Tampon circulaire 120 points, estimation d'autonomie par pente de décharge et testeur Hz/clics opt-in (0 % CPU hors test) intégrés et vérifiés en `--demo`. |
| Interface GPUI (7 onglets) | 🟢 | Chaque onglet ouvert et capturé en démo ; interactions testées par automatisation. |
| Zone de notification, icône batterie | 🟢 | Fermer/rouvrir sans fuite (6 cycles), pause, quitter, dessin GDI de la pastille testés sous Windows 11 ; l'affichage surécran réel dépend de la lecture batterie du matériel. |
| Mise à jour intégrée | 🟢 + réseau réel | API GitHub réelle (dernière release, 404), téléchargement et remplacement testés ; cycle complet téléchargement → remplacement → redémarrage à valider sur une release publiée. |
| Valorant / Vanguard | ⚠️ | Non testable ici ; aucun risque de bannissement garanti, à vérifier en jeu. |
| Autres modèles Logitech | ⚠️ | Protocole générique, mais seul le G502 X PLUS a été branché ; les fonctions absentes sont masquées ou signalées. |
| Plateformes | ⚠️ | Windows uniquement pour le hook souris, la notification, l'injection de touches, l'éclairage dynamique Windows et la mise à jour ; ailleurs la CLI HID++ compile mais le remap universel n'est pas disponible. |
| Veille profonde | ⚠️ | Après ~3 min d'inactivité la souris ne répond plus jusqu'au réveil : les commandes échouent avec « aucun périphérique HID++ 2.0 détecté ». |

**Mémoire (mesures indicatives, build release, mode démo)** : working set ~68 Mo fenêtre ouverte au premier lancement, ~28–30 Mo après réouverture, ~2–3 Mo fenêtre fermée dans la notification ; la mémoire privée validée (~100–145 Mo ouverte, ~105 Mo fermée) reflète les ressources GPU/GPUI partagées, pas une fuite.

### Structure du projet

```
.github/workflows/release.yml   CI Windows : build, portable, installateur NSIS, release GitHub
crates/
  logi-hid/                     bibliothèque HID++ 2.0 : transport hidapi, fonctions, simulateur, 29 tests
  dfwghub/                      application DFWGHub
    build.rs                    icône, version et DFWGHUB_BUILD_ID intégrés au binaire (Windows)
    src/main.rs                 point d'entrée (GUI ou CLI)
    src/commands.rs             sous-commandes CLI (clap)
    src/engine.rs               moteur : découverte, profils, remap hybride, RGB live, signaux externes, journal
    src/model.rs                configuration, profils, macros, liaisons, touches FR/EN, réglages RGB et signaux
    src/slots.rs                table des 11 boutons et plan de mappage 0x8110
    src/platform.rs             SendInput (Unicode), lancement d'apps/URLs/PowerShell, hook de secours, UIPI, UAC, tâche admin, DWM
    src/tray.rs                 icône de notification (pastille batterie), info-bulle, menu
    src/rgb_api.rs              serveur HTTP/1.1 local (127.0.0.1) et client CLI pour les signaux RGB
    src/rgb_live.rs             animations RGB, signaux externes, échantillonneur d'écran, visualiseur audio (WASAPI)
    src/update.rs               mise à jour GitHub : API, WinHTTP, téléchargement, remplacement
    src/devops.rs               accès périphériques réels/simulés (DeviceOps)
    src/gui/                    interface GPUI : theme, widgets, devices, sensors, buttons, lighting, profiles, log, updates
    themes/openlogi.json        thème
    assets/                     rendus officiels G502 X PLUS, icônes
installer/DFWGHub.nsi           script NSIS (installation par utilisateur, désinstalleur)
artifacts/                      captures de l'interface + infographies SVG
research/                       analyse REA de G HUB et références Solaar
LICENSE                         licence MIT
```

### Recherche préalable (REA)

Avant d'écrire du code, le fonctionnement de G HUB a été inspecté avec REA (analyse statique, sans exécuter le bundle) : `research/ghub-app-summary.json` (synthèse de `app.asar`, 130 fichiers inventoriés, 207 constats) et `research/ghub-app-evidence.json` (preuves complètes, 78 Mo, non versionné). Conclusion : le front de G HUB est Electron/JavaScript et les échanges matériels passent par des composants natifs Logitech. `research/refs/` contient des extraits de **Solaar** (GPL-2.0, documentation du protocole uniquement, aucun code repris). C'est ce qui a guidé le choix d'un binaire Rust natif parlant HID++ 2.0 directement.

## Licences et attributions

- **DFWGHub** : licence [MIT](LICENSE), © DFWGHub contributors.
- **Présentation** : inspirée d'**[OpenLogi](https://github.com/AprilNEA/OpenLogi)** (MIT OR Apache-2.0) — palette, thèmes clair/sombre, mise en page des onglets et de la vue Boutons.
- **[gpui-kit](https://github.com/longbridge/gpui-kit)** v0.8.1 (Apache-2.0) : composants et ouverture de fenêtre.
- **[GPUI](https://github.com/zed-industries/zed)** (`gpui-pre` 0.3.10, Apache-2.0, Zed Industries) : moteur d'interface.
- **Rendus du G502 X PLUS** : images officielles Logitech, © Logitech. Logitech, G HUB et G502 X PLUS sont des marques de Logitech Europe S.A. ou de ses filiales ; DFWGHub est un projet indépendant, sans affiliation avec Logitech.
- **Solaar** : extraits de référence dans `research/refs/`, © leurs auteurs, GPL-2.0 — documentation uniquement, non liés au binaire.
- **REA** : sorties d'analyse dans `research/`, utilisées comme référence de conception.
