# Guide Utilisateur HeelonBackup

> **Note** : Ceci est la version française du guide utilisateur. Pour la version
> anglaise, voir [user_guide.md](user_guide.md).

## Table des Matières

1. [Introduction](#-introduction)
2. [Installation](#-installation)
3. [Configuration](#️-configuration)
4. [Utilisation de Base](#-utilisation-de-base)
5. [Mode Interactif](#️-mode-interactif)
6. [Fonctionnalités Avancées](#-fonctionnalités-avancées)
7. [Dépannage](#-dépannage)
8. [Considérations de Sécurité](#️-considérations-de-sécurité)

## 📖 Introduction

HeelonBackup est un outil de sauvegarde en ligne de commande conçu pour les
utilisateurs Linux qui souhaitent effectuer des sauvegardes fiables de leurs
données vers un NAS Synology (ou tout stockage compatible SMB) via le protocole
SMB.

### Fonctionnalités Clés

- **Sauvegardes Fiables** : Vérification de l'intégrité des données via
  checksums SHA-256
- **Transfers Parallèles** : Utilisation de plusieurs sessions smbclient pour
  maximiser les performances
- **Flexible** : Répertoires sources et motifs d'exclusion personnalisables
- **Transparent** : Rapports de statut clairs et suivi de progression
- **Restauration** : Possibilité de restaurer des fichiers individuels ou des
  sauvegardes complètes

### Cas d'Utilisation

- Sauvegarde de laptop personnel vers NAS Synology
- Sauvegarde de serveur domestique
- Sauvegarde de documents importants
- Sauvegarde de fichiers multimédias (photos, vidéos, musique)
- Sauvegarde de fichiers de configuration

## 🚀 Installation

### Prérequis

Avant d'installer HeelonBackup, assurez-vous d'avoir les éléments suivants :

1. **Système Linux** : Fedora 44+ ou toute distribution récente avec glibc 2.34+
2. **Compilateur Rust** : Dernière version stable (Rust 2024 edition)
3. **Client SMB** : `smbclient` doit être installé

### Installation des Prérequis

#### Sur Fedora/RHEL/CentOS

```bash
sudo dnf install samba-client rust cargo git
```

#### Sur Debian/Ubuntu

```bash
sudo apt-get install smbclient rust cargo git
```

#### Sur Arch Linux

```bash
sudo pacman -S smbclient rust git
```

### Installer HeelonBackup

#### Méthode 1 : Depuis les sources (Recommandé)

```bash
# Cloner le dépôt
git clone https://github.com/ppaperso/heelonbackup.git
cd heelonbackup

# Compiler, installer dans ~/.cargo/bin et vérifier la version active
just install          # ou : bash scripts/install.sh
```

Pour mettre à jour, lancez `git pull` puis de nouveau `just install`.
`just build-release` seul ne met pas à jour la commande installée. Le script
signale toute copie plus ancienne prioritaire dans votre PATH (par exemple dans
`/usr/local/bin/`).

#### Méthode 2 : En utilisant Cargo

```bash
cargo install --git https://github.com/ppaperso/heelonbackup.git
```

#### Méthode 3 : Téléchargement manuel

1. Télécharger le binaire de la dernière version depuis GitHub
2. Le rendre exécutable : `chmod +x heelonbackup`
3. Le placer dans votre PATH (par exemple, `/usr/local/bin/`)

### Vérifier l'installation

```bash
heelonbackup --help
```

Cela devrait afficher le message d'aide avec toutes les commandes disponibles.

## ⚙️ Configuration

### Configuration rapide

La manière la plus simple de commencer est de laisser HeelonBackup créer une
configuration par défaut :

```bash
heelonbackup config init
```

Cela crée un fichier de configuration à `~/.config/heelonbackup/config.json`.

### Emplacement du fichier de configuration

Par défaut, HeelonBackup recherche son fichier de configuration à :

```text
~/.config/heelonbackup/config.json
```

Vous pouvez spécifier un fichier de configuration différent en utilisant
l'option `--config` ou `-c` :

```bash
heelonbackup --config /chemin/vers/votre/config.json backup
```

### Options de Configuration

Voici une explication détaillée de toutes les options de configuration :

#### Configuration SMB (`smb`)

<!-- markdownlint-disable MD013 -->

| Option | Type | Obligatoire | Défaut | Description |
| --- | --- | --- | --- | --- |
| `url` | chaîne | Oui | - | URL du partage SMB (par ex., `smb://192.168.1.100/backup`) |
| `username` | chaîne | Oui | - | Nom d'utilisateur pour l'authentification SMB |
| `keyring` | booléen | Non | false | Active le trousseau de session pour SMB |
| `workgroup` | chaîne | Non | null | Nom du groupe de travail ou domaine |
| `timeout` | entier | Non | 30 | Délai d'attente de connexion en secondes |
| `encrypt` | booléen | Non | true | Exiger le chiffrement SMB3 |

<!-- markdownlint-enable MD013 -->

**Exemple :**

```json
"smb": {
  "url": "smb://192.168.1.100/backup",
  "username": "utilisateur_sauvegarde",
  "workgroup": "GROUPEDETRAVAIL",
  "timeout": 60,
  "encrypt": true
}
```

#### Configuration de Sauvegarde (`backup`)

<!-- markdownlint-disable MD013 -->

| Option | Type | Obligatoire | Défaut | Description |
| --- | --- | --- | --- | --- |
| `sources` | tableau | Non | ["/home"] | Répertoires à sauvegarder |
| `excludes` | tableau | Non | [] | Motifs à exclure (syntaxe glob) |
| `max_file_size` | entier | Non | 0 | Taille maximale des fichiers en octets (0 = illimité) |
| `workers` | entier | Non | Nombre de CPU | Nombre de workers parallèles |

<!-- markdownlint-enable MD013 -->

**Exemple :**

```json
"backup": {
  "sources": ["/home/user/Documents", "/home/user/Images"],
  "excludes": ["*.cache*", "*.thumbnails*", ".Corbeille*"],
  "max_file_size": 1073741824,
  "workers": 4
}
```

#### Configuration de Stockage (`storage`)

<!-- markdownlint-disable MD013 -->

| Option | Type | Obligatoire | Défaut | Description |
| --- | --- | --- | --- | --- |
| `base_dir` | chaîne | Non | "heelonbackup" | Répertoire de base sur le NAS pour les sauvegardes |
| `retention` | entier | Non | 5 | Nombre de sauvegardes à conserver |

<!-- markdownlint-enable MD013 -->

**Exemple :**

```json
"storage": {
  "base_dir": "mes_sauvegardes",
  "retention": 10
}
```

#### Options Générales

<!-- markdownlint-disable MD013 -->

| Option | Type | Requis | Défaut | Description |
| --- | --- | --- | --- | --- |
| `log_level` | string | Non | "warn" | Niveau de logs de diagnostic (error, warn, info, debug, trace) |
| `language` | string | Non | "en" | Langue de la console interactive : « en » ou « fr » (modifiable via l'entrée « Langue / Language » du menu) |

<!-- markdownlint-enable MD013 -->

### Variables d'Environnement

HeelonBackup prend en charge les variables d'environnement suivantes :

#### `HEELONBACKUP_SMB_PASSWORD`

Avec `"keyring": true` dans `smb`, le trousseau de session est consulté en
priorité en mode interactif ; voir [Authentification](configuration.md#authentication).
Sinon, ou si le secret est absent, le mot de passe SMB est demandé via une
**saisie masquée** au lancement de la connexion NAS (la console interactive le
demande une seule fois par session, en mémoire uniquement) — il n'est jamais lu
depuis l'environnement, jamais stocké dans l'historique du shell, et jamais
affiché :

```bash
heelonbackup backup   # demande « SMB password for user@nas : » (saisie masquée)
```

**Runs non interactifs uniquement** (scripts, cron, `sudo` sans tty) : fournir
le mot de passe via la variable d'environnement :

```bash
# Run non interactif (script/cron) avec le mot de passe depuis l'environnement
HEELONBACKUP_SMB_PASSWORD="votre_mot_de_passe_secure" heelonbackup backup
```

Ceci est la méthode **recommandée** pour fournir le mot de passe, car elle est
plus sécurisée que de le stocker dans un fichier de configuration.

#### `RUST_LOG`

Contrôle le niveau de verbosité des logs :

```bash
# Niveau de log debug
export RUST_LOG=heelonbackup=debug

# Niveau info (par défaut)
export RUST_LOG=heelonbackup=info

# Niveau warning uniquement
export RUST_LOG=heelonbackup=warn
```

### Exemple de Configuration Complète

```json
{
  "smb": {
    "url": "smb://192.168.1.100/backup",
    "username": "utilisateur_sauvegarde",
    "workgroup": "GROUPEDETRAVAIL",
    "timeout": 60,
    "encrypt": true
  },
  "backup": {
    "sources": ["/home/user/Documents", "/home/user/Images", "/home/user/Projets"],
    "excludes": [
      "*.cache*",
      "*.thumbnails*",
      ".Corbeille*",
      ".local/share/Trash*",
      "node_modules",
      ".git",
      "target",
      ".vscode",
      ".idea"
    ],
    "max_file_size": 1073741824,
    "workers": 4
  },
  "storage": {
    "base_dir": "heelonbackup",
    "retention": 5
  }
}
```

### Validation de la Configuration

Pour vérifier si votre configuration est valide :

```bash
heelonbackup config check
```

Cette commande vérifie la structure JSON, les champs inconnus, les valeurs, les
exclusions, les chemins des sources ordinaires et scellées, ainsi que le
répertoire de préparation des archives. Elle affiche chaque source scellée et
son archive, ou indique qu'aucune n'est configurée. Elle ne contacte pas le NAS,
n'accède pas au trousseau et ne vérifie pas le contenu des fichiers : son succès
ne garantit pas qu'une sauvegarde ou une restauration réussira. Un champ inconnu
fait échouer ce contrôle, même si les autres commandes l'ignorent actuellement.

Pour voir les sources configurées (✓ trouvée sur le disque, ✗ absente) et les
motifs d'exclusion :

```bash
heelonbackup config sources
```

## 🎯 Utilisation de Base

### Réaliser votre première sauvegarde

Une fois que vous avez configuré HeelonBackup, réaliser une sauvegarde est
simple :

```bash
heelonbackup backup
```

Cela va :

1. Scanner tous les fichiers dans vos répertoires sources configurés
2. Exclure les fichiers correspondant à vos motifs d'exclusion
3. Transférer les fichiers vers votre NAS via SMB
4. Vérifier la présence et la taille des fichiers si la vérification est activée
5. Créer un manifest avec toutes les métadonnées de sauvegarde

Les fichiers ignorés et les sources configurées introuvables produisent un
avertissement, même en dry-run. Vérifiez les détails avant de continuer. Les
exclusions intentionnelles ne sont pas comptées comme éléments ignorés. La
rétention ne s'applique pas après un backup incomplet ; seuls les backups
complets sans erreur comptent dans sa limite. Une vérification approfondie
contrôle les empreintes des fichiers sauvegardés, pas ceux jamais sauvegardés.

Le bilan final regroupe les éléments ignorés par motif et les échecs par motif et
par dossier (par exemple `131 × verification failed: missing on the NAS — in
/home/user/.local/share/uv/…`) : le dossier à exclure saute aux yeux. Quand la
rétention ne s'applique pas, le bilan dit pourquoi et combien de sauvegardes, de
quelle taille totale, le NAS conserve désormais. Les liens symboliques sont
enregistrés, pas ignorés.

### Sceller les sources sensibles

SMB3 chiffre le transport, pas les fichiers stockés sur le NAS. Configurez les
[sources scellées](configuration.md#sealed-sources) pour protéger les clés SSH
au repos. Retirez `~/.ssh` des sources ordinaires ; une source parente peut
rester, car les chemins scellés sont automatiquement exclus des scans en clair.
Le chiffrement age est intégré : aucun exécutable `age` à installer pour
sceller.

Pour une base de données, fermez l'application et scellez le dossier contenant
la base et ses éventuels fichiers de journal ou WAL, ou utilisez un export
cohérent de la base. Ajoutez les autres dossiers sensibles, comme les codes de
récupération, en sources scellées distinctes. Seuls les chemins configurés sont
protégés ; l'ensemble du dossier personnel n'est pas chiffré automatiquement.

`config check` et `backup` (y compris en dry-run) avertissent quand des secrets
connus seraient stockés en clair : `.ssh`, `.gnupg`, `.aws`, `.azure`, `.kube`,
`.docker/config.json`, `.config/gcloud`, `.config/gh`, `.local/share/keyrings`,
`.password-store`, `.netrc` et `.git-credentials`. Scellez-les ou excluez-les.
L'avertissement ne bloque pas la sauvegarde, ne change pas le code de sortie et
ne peut pas connaître vos autres secrets (fichiers `.env`, exports, codes de
récupération).

**Tout peut se faire depuis la console**, sans commandes de préparation :

1. **Sceller les sources (`e`) → Ajouter/modifier une source scellée** :
   choisissez `~/.ssh`, `ssh.tar.gz.age` et le staging proposé. Le plan est
   affiché avant confirmation de l'enregistrement ; les autres sources restent
   inchangées. Vous pouvez répéter pour ajouter d'autres éléments.
2. **`e` → Enregistrer/remplacer la passphrase dans le trousseau** : confirmez
   l'avertissement, puis saisissez deux fois la passphrase masquée. Elle n'est
   jamais enregistrée dans le JSON. Le trousseau de session doit être
   déverrouillé. Conservez une copie hors ligne ; remplacer le secret ne modifie
   pas les anciennes archives, qui nécessitent toujours leur ancienne
   passphrase. Une variable `HEELONBACKUP_SEAL_PASSPHRASE` définie reste
   prioritaire.
3. **`e` → Sauvegarder uniquement les archives scellées** : dry-run obligatoire,
   puis confirmation explicite lorsque la suppression NAS est terminée, et
   saisie SMB masquée. Le scellement est automatique avant le transfert. Cette
   sauvegarde est partielle et ne déclenche aucune rétention des backups
   complets. Ce choix est aussi disponible dans **Lancer une sauvegarde**.

Pour effacer les résumés des anciennes sauvegardes supprimées sur le NAS :
**Statut / historique (`s`) → Effacer l'historique local** affiche les fichiers
concernés puis demande confirmation (Non par défaut). Seuls les résumés locaux
de l'environnement courant sont supprimés ; configuration, fichiers sources,
liens, dossiers et backups NAS ne sont pas touchés. Le tableau de bord recharge
l'historique après l'opération. Aucune connexion NAS n'est nécessaire.

Enregistrez une **passphrase de récupération forte et unique** dans le trousseau
de session. `secret-tool store` la lit sur stdin ; cet exemple Bash masque la
saisie et ne la place pas dans les arguments des processus :

```bash
read -r -s -p 'Passphrase de scellement : ' seal_passphrase; printf '\n'
printf '%s' "$seal_passphrase" | \
  secret-tool store --label="heelonbackup seal" heelonbackup seal
unset seal_passphrase
heelonbackup seal --dry-run
heelonbackup seal
```

Conservez aussi la passphrase dans un gestionnaire de mots de passe hors ligne
ou un kit de récupération indépendant. Ne vérifiez pas le secret en affichant la
sortie de `secret-tool lookup`. Cron peut manquer d'un trousseau déverrouillé ou
d'un bus de session : déverrouillez le trousseau via votre session graphique, ou
fournissez `HEELONBACKUP_SEAL_PASSPHRASE` via un fournisseur de secrets fiable.
`secret-tool` n'a pas de sous-commande `unlock`. Un échec ou timeout bloque la
sauvegarde ; aucun repli vers une sauvegarde en clair.

Chaque vraie sauvegarde recrée toutes les archives chiffrées automatiquement. Le
staging est créé en 0700, les archives en 0600 ; les sauvegardes complètes les
incluent automatiquement, sans ajouter le staging aux sources. Les dry-runs ne
lisent pas le trousseau, n'écrivent rien et ne peuvent pas estimer les nouvelles
tailles d'archives. Une sauvegarde partielle inclut les archives seulement si
ses chemins recouvrent des sources sensibles ou le staging.

Pour récupérer, restaurez normalement le fichier chiffré, puis installez `age`
(ou `rage`, compatible) sur la machine de récupération. Dans un **nouveau
dossier privé**, déchiffrez entièrement avant d'extraire : ne transmettez pas
une sortie partielle non authentifiée directement à tar.

```bash
heelonbackup restore BACKUP --target /tmp/restore \
  --path /home/user/.local/share/heelonbackup/sealed/ssh.tar.gz.age
umask 077
mkdir /tmp/ssh-recovery
# age demande la passphrase sauvegardée indépendamment
age -d -o /tmp/ssh-recovery/ssh.tar.gz \
  /tmp/restore/home/user/.local/share/heelonbackup/sealed/ssh.tar.gz.age &&
  tar xzf /tmp/ssh-recovery/ssh.tar.gz -C /tmp/ssh-recovery
```

Inspectez le `.ssh` récupéré avant de le copier chez vous ; supprimez l'archive
de récupération en clair après usage. **Les anciens backups NAS en clair ne sont
pas modifiés.** Supprimez ces copies (snapshots et corbeilles compris) et
renouvelez les clés privées exposées si le NAS ou ses comptes ont pu être
compromis.

### Rechercher les anciennes clés privées sur un partage monté

```bash
just scan-cles-nas /mnt/nas
# Analyse de toutes les tailles (plus lent) :
MAX_BYTES=0 just scan-cles-nas /mnt/nas
# Rapport sans barre de progression dans le fichier :
just scan-cles-nas /mnt/nas > rapport-cles.txt
```

Le script exige Python 3.15.0 minimum, avec `python3.15` disponible dans le
PATH, sans paquet supplémentaire. Les tests utilisent explicitement Python 3.15.
Il ne supprime rien et n'affiche jamais le contenu des fichiers. Il inventorie
un seul système de fichiers, sans suivre les liens, puis lit les fichiers par
blocs, y compris les fichiers binaires. La barre sur stderr affiche la
progression en octets, le nombre de fichiers et de détections, la durée et une
estimation du temps restant ; elle n'apparaît que sur un terminal. L'inventaire
a un indicateur sans pourcentage, puisque le total n'est pas encore connu.

Le chemin doit être un dossier local du partage **déjà monté**, pas une URL
`smb://`. Les liens et montages imbriqués ignorés sont affichés : lancez une
recherche sur chaque véritable cible. Un inventaire sans fichier retourne **2**
et signale une recherche incomplète, même si le dossier local existe.

`NOM_SUSPECT` signale un nom à examiner, pas une preuve de fuite. `CLE_PRIVEE`
signale un marqueur de clé privée (OpenSSH, PEM, PuTTY), pas nécessairement une
clé appartenant à votre compte. Les chemins sont encodés comme chaînes JSON afin
de préserver espaces et retours à la ligne sans injecter de commandes terminal.

Codes de sortie : **0** aucun marqueur dans les fichiers examinés, **1**
marqueurs trouvés, **2** recherche incomplète ou erreur, **130** interruption.
Le plafond par défaut est de 10 Mio, borne incluse ; les fichiers plus grands
rendent la recherche incomplète. `MAX_BYTES=0` retire ce plafond. Les erreurs
sont affichées explicitement. Les archives ne sont pas décompressées, les
fichiers chiffrés ne sont pas déchiffrés ; corbeilles, snapshots et autres
partages sont à vérifier séparément. Même un résultat sans marqueur ne garantit
donc pas l'absence de copies.

### Suivi de la progression

Pendant la sauvegarde, vous verrez :

- Une barre de progression montrant l'avancement du transfert
- Le nombre de fichiers et la taille
- Le temps estimé restant (ETA)
- La vitesse de transfert

Exemple de sortie :

```text
Scanning /home/user... ✓
Found 12,487 files to back up (45.67 GB)
Transferring files... [==========>          ] 1248/12487 4.56 GB/s ETA 2m 30s
```

### Vérification du statut de sauvegarde

Pour voir le statut de votre dernière sauvegarde :

```bash
heelonbackup status
```

Cela affiche :

- Nom de la sauvegarde (horodatage)
- Heures de début et de fin
- Nombre de fichiers sauvegardés
- Taille totale
- Vitesse de transfert
- Statut (complété, complété avec erreurs, échoué)

Les heures sont affichées dans le fuseau horaire local du système. Les nouveaux
manifestes enregistrent les horodatages en UTC ; les anciens manifestes avec un
décalage horaire restent lisibles.

Pour plus de détails :

```bash
heelonbackup status --detailed
```

### Afficher toutes les sauvegardes

Pour voir une liste de toutes les sauvegardes sur votre NAS :

```bash
heelonbackup list
```

Cela montre toutes les sauvegardes avec leur statut, taille et horodatage.

Pour seulement vérifier que le NAS est joignable (aucun mot de passe nécessaire)
:

```bash
heelonbackup ping   # code de sortie 0 = en ligne, 1 = hors ligne
```

### Vérification d'une sauvegarde

Pour vous assurer que votre sauvegarde est complète et intacte :

```bash
heelonbackup verify
```

Pour une vérification approfondie qui télécharge et vérifie chaque fichier :

```bash
heelonbackup verify --deep
```

**Note** : La vérification approfondie peut prendre beaucoup de temps et
utiliser une bande passante importante.

### Restauration de fichiers

Pour restaurer des fichiers depuis une sauvegarde :

```bash
# Simulation : plan affiché, rien n'est écrit
heelonbackup restore 20261007_143022 --target /home/user/restaure --dry-run

# Restauration réelle sous un dossier cible (sans --dry-run, les fichiers sont écrits)
heelonbackup restore 20261007_143022 --target /home/user/restaure

# Restaurer uniquement certains chemins d'origine (répétable)
heelonbackup restore 20261007_143022 --target /home/user/restaure \
  --path /home/user/Documents --path /home/user/Pictures

# Écraser les fichiers existants différents, et lister l'action prévue par fichier
heelonbackup restore 20261007_143022 --target /home/user/restaure --overwrite --list
```

Remplacez `20261007_143022` par le nom de votre sauvegarde (horodatage). Sans
`--target`, les fichiers sont restaurés à leurs emplacements absolus d'origine.
Les liens symboliques sont recréés avec leur cible d'origine, même avec
`--target` : une cible absolue pointe toujours vers l'emplacement d'origine.
Dans la console interactive (`heelonbackup` sans sous-commande), un dry-run est
toujours affiché d'abord et une confirmation explicite est requise avant toute
écriture.

## 🖥️ Mode Interactif

Exécuter `heelonbackup` **sans sous-commande** ouvre la console interactive, un
tableau de bord plein écran :

<!-- markdownlint-disable MD013 -->

```text
 HeelonBackup v0.1.0   PROD                                     2026-11-06 14:32:05    EN | FR
╭ NAS ─────────────────────────────────────╮╭ Dernière sauvegarde ───────────────────────────╮
│ ● EN LIGNE  192.168.1.100:445 · 3 ms     ││ Statut       Terminée                          │
│ Partage      //192.168.1.100/backup      ││ Date         2026-11-05 22:00 (il y a 16 h)    │
│ Dossier      laptop/heelonbackup         ││ Taille       12.40 GiB · 41238 fichiers        │
│ Sources      (3) ~/Documents, ~/Pictures,││ Durée        18m 02s                           │
│ Rétention    7                           ││                                                │
│ Chiffrement  activé                      ││                                                │
╰──────────────────────────────────────────╯╰────────────────────────────────────────────────╯
╭ Actions ──────────────────╮╭ Terminal — ⠹ En cours : Lancer une sauvegarde ────────────────╮
│▶ b Lancer une sauvegarde  ││14:30:04   Files:  41238 (12.40 GiB)                           │
│  s Statut / historique    ││14:30:05 Connected to //192.168.1.100/backup                   │
│  n Sauvegardes sur le NAS ││                                                               │
│  v Vérifier une sauvegarde││                                                               │
│  r Restaurer              ││                                                               │
│  c Configuration          ││                                                               │
│  L Langue / Language      ││ Uploading 48% · 5.95 GiB/12.40 GiB · 85 MiB/s · ETA 1m 17s    │
│  q Quitter                ││                                                               │
╰───────────────────────────╯╰───────────────────────────────────────────────────────────────╯
 Ctrl-C interrompre · Tab changer de panneau
```

<!-- markdownlint-enable MD013 -->

- **En-tête** : version, environnement (`DEV` en rouge quand
  `HEELONBACKUP_ENV=dev`, `PROD` sinon), date et heure en direct, langue active.
- **Panneau NAS** : `EN LIGNE` / `HORS LIGNE` avec le temps de réponse, vérifié
  en arrière-plan toutes les 15 secondes et après chaque opération (connexion
  TCP au port SMB : aucun mot de passe nécessaire, même vérification que
  `heelonbackup ping`), plus le partage, le dossier, les sources, la rétention
  et le chiffrement issus de la configuration.
- **Panneau Dernière sauvegarde** : statut, date et ancienneté, taille, nombre
  de fichiers et durée de la dernière sauvegarde faite depuis cet ordinateur ;
  le dernier succès s'il diffère, et un avertissement au-delà de 7 jours.
- **Panneau Terminal** : la sortie de l'opération en cours, horodatée, et sa
  progression en direct (pourcentage, tailles, débit, temps restant). Voir «
  Focus » ci-dessous pour la faire défiler.
- **Actions** : choix avec `↑` `↓` + `Entrée`, ou via la lettre de raccourci
  affichée devant chaque entrée.
- **Focus** : les flèches agissent sur le panneau à la bordure épaisse cyan.
  `Tab` (ou `→` / `←`) passe d'Actions à Terminal. Dans le terminal, `↑` `↓`
  défilent ligne par ligne, `PgPréc` / `PgSuiv` par page, `Début` / `Fin` vont
  en haut / en bas, et `Échap` revient au menu ; les lettres de raccourci
  restent actives. Quand la sortie d'une opération ne tient pas (ex. la
  configuration), le terminal prend le focus et l'affiche depuis sa première
  ligne.

Actions :

- **Lancer un backup** : les sources configurées sont d'abord listées (✓
  trouvée, ✗ absente, plus le nombre de motifs d'exclusion), puis on choisit
  entre elles (sauvegarde complète, applique la rétention) et des
  fichiers/dossiers précis (sauvegarde partielle, ne déclenche jamais la
  rétention) ; un **dry-run est toujours proposé d'abord**, et un vrai transfert
  ne démarre qu'après une confirmation explicite.
- **Statut / historique** : résumé, vue détaillée, historique complet, ou
  suppression confirmée des résumés locaux uniquement.
- **Sauvegardes sur le NAS** : toutes les sauvegardes stockées sur le NAS (même
  affichage que `heelonbackup list`).
- **Vérifier un backup** : choix d'un backup sur le NAS (ou du dernier
  utilisable), avec vérification approfondie SHA-256 optionnelle.
- **Restaurer** : choix d'un backup, d'un dossier cible (vide = emplacements
  d'origine) et de filtres de chemins optionnels ; un dry-run est toujours
  exécuté d'abord.
- **Sceller les sources** (`e`) : création locale d'archives, sauvegarde des
  archives uniquement (dry-run obligatoire), ajout/modification d'une source, ou
  enregistrement masqué de la passphrase dans le trousseau. Chaque
  écriture/transfert demande confirmation.
- **Configuration** (`c`) : affichage, sources/exclusions, validation et chemin.
  « Modifier les réglages courants dans la console » permet de modifier le NAS,
  l'utilisateur et le groupe SMB, le trousseau, le chiffrement, les sources,
  exclusions, dossier NAS et rétention. Chaque modification est validée et
  demande confirmation avant l'enregistrement. Le mode DEV ou PROD et le chemin
  du fichier sont affichés ; les autres réglages sont conservés. L'éditeur
  externe et la configuration guidée d'une source scellée restent disponibles.
- **Langue / Language** (`L`) : bascule la console entre anglais et français ;
  le choix est enregistré dans le fichier de configuration (`"language" : "en"`
  ou `"fr"`, défaut `"en"`). La sortie des opérations dans le panneau Terminal
  reste en anglais, comme en CLI.

Chaque flux utilise le même moteur que les commandes CLI : la sortie affichée
dans le panneau Terminal est identique à celle de la CLI. Le mot de passe SMB
provient du trousseau activé ou est demandé **une seule fois par session** dans
une boîte de saisie masquée
(jamais affiché), gardé en mémoire uniquement et oublié à la fermeture de la
console ou si le NAS le refuse ; `HEELONBACKUP_SMB_PASSWORD` n'est utilisée que
pour les runs non interactifs. Dans une boîte de dialogue, `Échap` / `Ctrl-C`
annulent et reviennent en arrière. Pendant une opération, `Ctrl-C` l'interrompt
et le tableau de bord reste ouvert ; sinon `q`, `Échap` ou `Ctrl-C` quittent
(code de sortie 0). Sans terminal, la console refuse de démarrer (code de sortie
1). Toute sous-commande conserve le comportement CLI classique.

Pour utiliser le mot de passe SMB déjà enregistré pour HeelonBackup dans le
trousseau de session, choisissez `c` → « Modifier les réglages courants dans la
console » → « Trousseau de session SMB », répondez oui puis confirmez. Cette
entrée est partagée : ne l'activez que pour le NAS et le compte correspondants.
Le trousseau doit être déverrouillé ; voir
[Authentification](configuration.md#authentication) pour les attributs attendus.

Le mode vient de l'environnement du terminal : `HEELONBACKUP_ENV=dev` sélectionne
DEV, sinon PROD. `just` sélectionne toujours DEV. La console affiche le mode et
`heelonbackup config path` indique le fichier utilisé. Pour démarrer
explicitement en production depuis un terminal où la variable est définie :

```bash
env -u HEELONBACKUP_ENV heelonbackup
```

## 🚀 Fonctionnalités Avancées

### Sauvegarder des chemins spécifiques

Vous pouvez sauvegarder des répertoires ou fichiers spécifiques qui ne sont pas
dans votre configuration :

```bash
heelonbackup backup /home/user/Documents /home/user/Images/Vacances
```

### Exclusions temporaires

Ajoutez des exclusions temporaires pour une sauvegarde spécifique :

```bash
heelonbackup backup --exclude "*.tmp" --exclude "*.log" --exclude "temp/"
```

### Mode Simulation (Dry Run)

Voir ce qui serait sauvegardé sans transférer de fichiers :

```bash
heelonbackup backup --dry-run
```

Ceci est utile pour :

- Tester votre configuration
- Voir quels fichiers seront inclus
- Estimer la taille et le temps de sauvegarde
- Détecter les fichiers illisibles (voir ci-dessous) : un script
  `fix-permissions.sh` est écrit à côté de l'historique local quand des
  fichiers ne peuvent pas être lus

### Sauvegardes Incrémentales

Réutiliser les fichiers inchangés de la sauvegarde précédente au lieu de les
re-transférer :

```bash
heelonbackup backup --incremental
```

Ou définissez `"incremental": true` dans la section `backup` de la configuration.
Seuls les fichiers nouveaux et modifiés sont transférés ; les fichiers inchangés
restent dans la sauvegarde qui contient leurs données, et `restore`/`verify` les
résolvent automatiquement. La rétention ne supprime jamais la base d'une
sauvegarde conservée : lancez périodiquement `heelonbackup backup --full`
(par exemple chaque semaine) pour permettre le nettoyage des anciennes chaînes.

Avant de réutiliser des fichiers, la sauvegarde vérifie qu'ils sont toujours sur
le NAS avec la bonne taille ; les fichiers manquants ou tronqués sont renvoyés.
Leur contenu n'est pas relu : lancez `heelonbackup verify --deep` de temps en
temps.

Les sauvegardes de chemins spécifiques sont toujours complètes. Un dry-run
montre le scan complet (le delta nécessite le NAS).

### Sauvegarder des Fichiers Root (VMs)

Les fichiers que votre utilisateur ne peut pas lire (images disque de VMs
appartenant à root, par exemple) font échouer le transfert. Le dry-run les
détecte et écrit un script `fix-permissions.sh` (à côté de l'historique local,
`~/.local/share/heelonbackup/` en production) :

```bash
heelonbackup backup --dry-run
# relisez le script généré, puis :
sudo bash ~/.local/share/heelonbackup/fix-permissions.sh
heelonbackup backup
```

Éteignez les VMs avant de sauvegarder leurs images disque pour des copies
cohérentes.

### Complétions Shell

Générez des complétions shell pour une utilisation plus facile :

#### Bash

```bash
heelonbackup completions bash > ~/.local/share/bash-completion/completions/heelonbackup
```

#### Zsh

```bash
heelonbackup completions zsh > ~/.local/share/zsh/site-functions/_heelonbackup
```

#### Fish

```bash
heelonbackup completions fish > ~/.config/fish/completions/heelonbackup.fish
```

Après avoir ajouté les complétions, redémarrez votre shell ou exécutez :

```bash
# Pour bash
source ~/.local/share/bash-completion/completions/heelonbackup

# Pour zsh
compinit
```

### Gestion de la Configuration

Gérez votre configuration de manière interactive :

```bash
# Créer une configuration par défaut
heelonbackup config init

# Éditer le fichier de configuration
heelonbackup config edit

# Valider la configuration
heelonbackup config check

# Afficher la configuration actuelle
heelonbackup config show
```

## 🔍 Dépannage

### Problèmes Courants et Solutions

#### 1. smbclient non installé

**Erreur :**

```text
error: smbclient is not installed
```

**Solution :**

```bash
# Fedora/RHEL
sudo dnf install samba-client

# Debian/Ubuntu
sudo apt-get install smbclient

# Arch Linux
sudo pacman -S smbclient
```

#### 2. Impossible de joindre le NAS

**Erreur :**

```text
error: cannot reach the NAS: connection failed
```

**Solution :**

- Vérifiez que le NAS est sous tension et connecté au réseau
- Vérifiez que le service SMB fonctionne sur le NAS
- Vérifiez l'adresse IP ou le nom d'hôte dans votre configuration
- Testez la connexion manuellement :

```bash
smbclient //nas-ip/share -U votre_utilisateur
```

#### 3. Échec de l'authentification

**Erreur :**

```text
error: smb authentication failed: session setup failed
```

**Solution :**

- Vérifiez votre nom d'utilisateur et mot de passe
- Vérifiez si l'utilisateur a accès au partage
- Sans secret dans le trousseau activé, le mot de passe est demandé masqué dans
  un terminal ; pour les
  scripts/cron, utilisez la variable d'environnement :

```bash
export HEELONBACKUP_SMB_PASSWORD="votre_mot_de_passe"
heelonbackup backup
```

- Assurez-vous que le groupe de travail/domaine est correct dans votre
  configuration

#### 4. Accès refusé

**Erreur :**

```text
error: smb operation failed: NT_STATUS_ACCESS_DENIED
```

**Solution :**

- Vérifiez que l'utilisateur a les permissions d'écriture sur le partage SMB
- Vérifiez les permissions du partage sur votre NAS Synology
- Assurez-vous que l'utilisateur a les droits d'accès corrects

#### 5. Fichier de configuration introuvable

**Erreur :**

```text
error: configuration file not found at ~/.config/heelonbackup/config.json
```

**Solution :**

```bash
# Initialiser la configuration
heelonbackup config init

# Ou spécifier un fichier de configuration personnalisé
heelonbackup --config /chemin/vers/config.json backup
```

#### 6. Fichier existe déjà

**Erreur :**

```text
error: smb operation failed: NT_STATUS_OBJECT_NAME_COLLISION
```

**Solution :**

- Cela signifie généralement que le fichier existe déjà sur le NAS
- HeelonBackup devrait gérer cela automatiquement
- Si cela persiste, vérifiez les fichiers en double dans vos sources de
  sauvegarde

#### 7. Espace insuffisant sur le NAS

**Erreur :**

```text
error: smb operation failed: NT_STATUS_DISK_FULL
```

**Solution :**

- Libérez de l'espace sur votre NAS
- Vérifiez si la politique de rétention fonctionne correctement
- Supprimez manuellement les anciennes sauvegardes si nécessaire

#### 8. Fichiers ne différant que par la casse

**Message (entrée ignorée) :**

```text
same path as another file except for letter case (the NAS ignores case): …
```

**Cause :** le partage du NAS ne distingue pas majuscules et minuscules :
`terminfo/E/Eterm` et `terminfo/e/eterm` y seraient le même fichier.
HeelonBackup sauvegarde le premier dans l'ordre de tri et ignore les autres au
lieu de les laisser l'écraser.

**Solution :**

- Ce sont en général des fichiers réinstallables (bases terminfo d'un Python ou
  d'une autre chaîne d'outils) : excluez leur dossier, par exemple
  `.local/share/uv/python`
- Pour vos propres fichiers, renommez l'un d'eux

Les sauvegardes antérieures à ce contrôle peuvent signaler ces fichiers en
`verification failed` (`missing on the NAS` ou taille incorrecte).

#### 9. Fichier modifié pendant la sauvegarde

**Message (entrée en échec) :**

<!-- markdownlint-disable MD013 -->

```text
changed during backup (still being written? close the application or exclude the file)
```

<!-- markdownlint-enable MD013 -->

**Cause :** le fichier a été modifié entre le calcul de son empreinte et la fin
de son envoi : la copie sur le NAS ne correspondrait pas à l'empreinte et ne
pourrait pas être restaurée. HeelonBackup réessaie une fois, puis le signale en
échec plutôt que de garder une copie non restaurable.

**Solution :**

- Fermez l'application qui écrit le fichier (navigateur, messagerie, base de
  données) avant la sauvegarde
- Excluez les fichiers toujours en cours d'écriture, comme les journaux ou les
  caches

### Mode Debug

Pour un dépannage détaillé, exécutez HeelonBackup avec le logging debug :

```bash
export RUST_LOG=heelonbackup=debug
heelonbackup backup
```

Cela affichera des informations détaillées sur :

- Le chargement de la configuration
- Le scan des fichiers
- La connexion SMB
- Les opérations de transfert
- Les détails des erreurs

### Tester la connexion SMB

Pour tester manuellement votre connexion SMB :

```bash
# Test de connexion de base
smbclient //nas-ip/share -U votre_utilisateur

# Avec mot de passe depuis l'environnement
PASSWD=votre_mot_de_passe smbclient //nas-ip/share -U votre_utilisateur

# Lister les fichiers dans le partage
smbclient //nas-ip/share -U votre_utilisateur -c "ls"
```

## 🛡️ Considérations de Sécurité

### Sécurité du Mot de Passe

**Meilleure Pratique** : utilisez une saisie masquée ou le trousseau de session
activé explicitement. Pour les runs non interactifs (scripts, cron), utilisez la
variable d'environnement ou un trousseau accessible, jamais un mot de passe en
dur :

```bash
export HEELONBACKUP_SMB_PASSWORD="votre_mot_de_passe"
```

Le mot de passe n'est jamais transmis dans les arguments de commande.

### Chiffrement

HeelonBackup prend en charge le chiffrement SMB3. Activez-le dans votre
configuration :

```json
{
  "smb": {
    "encrypt": true
  }
}
```

Cela chiffrera toutes les données transmises entre votre ordinateur et le NAS.

### Sécurité du Réseau

- Utilisez un réseau sécurisé pour les sauvegardes
- Envisagez d'utiliser un VPN si vous sauvegardez sur Internet
- Maintenez le firmware de votre NAS à jour
- Utilisez des mots de passe forts pour l'accès SMB

### Intégrité des Données

HeelonBackup utilise des checksums SHA-256 pour garantir l'intégrité des
données :

- Chaque fichier est haché avant le transfert ; un fichier modifié entre le
  calcul de son checksum et la fin de son envoi est réessayé, puis signalé en
  échec
- Les checksums sont stockés dans le manifest de sauvegarde
- Le manifest est envoyé sous un nom temporaire, puis renommé : un envoi
  interrompu ne laisse jamais de manifest tronqué
- Les fichiers peuvent être vérifiés après le transfert
- La vérification approfondie télécharge et re-hache les fichiers

### Permissions

- Les fichiers sont sauvegardés avec leurs permissions Unix originales
- Le manifest de sauvegarde stocke les informations de permissions
- Les fichiers restaurés conservent leurs permissions d'origine

## 📈 Conseils de Performance

### Optimiser la Vitesse de Sauvegarde

1. **Augmenter les Workers** : Plus de workers parallèles peuvent améliorer la
   vitesse de transfert :

   ```json
   "backup": {
     "workers": 8
   }
   ```

2. **Utiliser une Connexion Filaires** : Le Wi-Fi peut être plus lent et moins
   fiable que l'Ethernet

3. **Planifier Pendant les Heures Creuses** : Exécutez les sauvegardes lorsque
   l'utilisation du réseau est faible

4. **Exclure les Gros Fichiers Temporaires** : Utilisez `max_file_size` pour
   ignorer les très gros fichiers qui changent souvent

### Réduire la Taille de Sauvegarde

1. **Ajouter des Motifs d'Exclusion** : Exclure les répertoires dont vous n'avez
   pas besoin :

   ```json
   "backup": {
     "excludes": ["*.cache*", "*.thumbnails*", "node_modules", ".git"]
   }
   ```

   Les chaînes d'outils réinstallées par leur gestionnaire sont de bons
   candidats (`.local/share/uv/python`, `.rustup/toolchains`, `.nvm/versions`) :
   voir les exclusions par défaut dans
   [le guide de configuration](configuration.md#default-exclusions). Une
   nouvelle configuration les contient ; une configuration existante garde sa
   propre liste.

2. **Utiliser max_file_size** : Ignorer les fichiers plus grands qu'une certaine
   taille :

   ```json
   "backup": {
     "max_file_size": 1073741824  // 1 Go
   }
   ```

### Surveiller les Performances

Utilisez la commande status pour voir les métriques de performance :

```bash
heelonbackup status
```

Cherchez le champ "Rate", qui indique la vitesse de transfert en Mo/s.

## 📊 Référence des Commandes

Pour une documentation complète des commandes, voir
[Référence CLI](cli_reference.md).

## 🤝 Obtenir de l'Aide

Si vous rencontrez des problèmes ou avez des questions :

1. **Consultez la Section Dépannage** : La plupart des problèmes courants sont
   couverts ci-dessus
2. **Examinez les Logs** : Exécutez avec `RUST_LOG=heelonbackup=debug` pour des
   informations détaillées
3. **Consultez la Documentation** : Voir les autres fichiers dans le répertoire
   `docs/`
4. **Ouvrez une Issue** : Si c'est un bug ou une demande de fonctionnalité,
   ouvrez une issue sur GitHub

## 📚 Ressources Additionnelles

- [Référence CLI](cli_reference.md) - Référence complète de la ligne de commande
- [Référence de Configuration](configuration.md) - Options de configuration
  détaillées
- [Guide de Contribution](../CONTRIBUTING.md) - Comment contribuer au projet
- [Politique de Sécurité](../SECURITY.md) - Politiques de sécurité et
  signalement des vulnérabilités
