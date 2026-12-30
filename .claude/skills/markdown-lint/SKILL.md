---
name: markdown-lint
description: >-
  Conventions Markdown de HeelonBackup et vérification avec markdownlint.
  Utiliser pour toute modification de fichiers Markdown du dépôt.
---

# Markdown — HeelonBackup

## Vérification

L'extension VS Code `davidanson.vscode-markdownlint` vérifie les fichiers
ouverts.
Ses réglages utilisateur ou espace de travail peuvent modifier les règles.
Le dépôt ne fournit pas de configuration Markdownlint : appliquer les règles par
défaut et ne pas les désactiver globalement pour masquer des problèmes.

Depuis la racine du dépôt, contrôler aussi les fichiers cachés et les skills :

```bash
npx --yes markdownlint-cli2@0.24.2 \
  "*.md" "docs/*.md" ".github/**/*.md" \
  ".claude/**/*.md" ".vibe/**/*.md"
```

Cette version utilise markdownlint 0.42.2, comme l'extension 0.63.1. Adapter la
version si l'extension est mise à jour. `npx` peut nécessiter un accès réseau ;
il ne crée pas de dépendance dans le dépôt. La commande couvre les skills des
trois agents (`.claude/`, `.github/`, `.vibe/`), dont les copies doivent rester
byte-identiques (voir la section « Skills synchronisés » du skill `rust-dev`).
Ne pas parcourir `target/`, `.heelonbackup/` ou les dépendances téléchargées.
Objectif : zéro erreur et zéro avertissement.

## Structure et règles

- Utiliser des titres hiérarchisés, descriptifs et uniques ; vérifier les liens
  vers les ancres avant et après un renommage.
- Vérifier les sommaires : les sélecteurs de variation des émojis peuvent faire
  partie des ancres générées.
- Séparer titres, listes, blocs de code et tableaux par des lignes vides.
- Indiquer le langage des blocs : `bash`, `json` ou `text` pour une sortie.
- Limiter la prose à 80 colonnes, sans couper les commandes ni les URL.
- Garder les tableaux continus : placer les notes avant ou après, jamais entre
  les lignes. Espacer les cellules et les séparateurs selon MD060.
- Si un tableau ou une sortie à largeur fixe ne peut pas être coupé sans casser
  son rendu, limiter l'exception MD013 au seul bloc concerné :

  ```markdown
  <!-- markdownlint-disable MD013 -->

  [tableau ou sortie à largeur fixe]

  <!-- markdownlint-enable MD013 -->
  ```

- Décrire les liens plutôt que d'utiliser « ici » ou « here ».
- Préserver le sens, les exemples exécutables, les traductions et les
  modifications préexistantes ; relancer le lint après toute correction.
