---
title: Rapport annuel
author: Camille Martin
date: 2026-01-31
reference: RA-2026-01
version: "1.1"
lang: fr
recipients:
  - { name: Dominique Petit, role: approver }
  - { name: Claude Moreau, role: reader }
revisions:
  - { version: "1.0", date: 2026-01-12, author: Camille Martin, description: Première version }
  - { version: "1.1", date: 2026-01-31, author: Camille Martin, description: Chiffres de décembre }
---

# Synthèse

Cet exemple montre ce qu’un document peut contenir, pour voir l’effet de chaque réglage.
Il a des mots en **gras** et en *italique*, un [lien](https://example.com), du `code` et
une note de bas de page.[^1]

[^1]: Le texte de la note.

- Premier point d’une liste
- Deuxième point
  - Un détail

1. Première étape
2. Deuxième étape

## Chiffres de l’année

| Trimestre | Ventes | Évolution |
| --- | ---: | ---: |
| Premier | 120 000 | 4 % |
| Deuxième | 134 500 | 12 % |
| Troisième | 128 200 | -5 % |
| Quatrième | 151 900 | 18 % |

### Par région

Le Nord progresse plus vite que le Sud. Le paragraphe suivant montre l’espace entre deux
paragraphes, et la façon dont les lignes d’un texte plus long se suivent sur la page, avec
l’alignement et l’interligne que vous avez choisis.

> Une citation, sur sa propre ligne.

#### Détails

Un titre du quatrième niveau.

# Points d’attention

> [!NOTE]
> Une information qui aide à lire le document.

> [!TIP]
> Une façon de mieux faire.

> [!IMPORTANT]
> Ce que le lecteur doit savoir.

> [!WARNING]
> Un risque à garder en tête.

> [!CAUTION]
> Ce qu’il ne faut pas faire.

# Suite

```python
def total(ventes):
    return sum(ventes)
```

Les projets de l’année prochaine sont présentés au conseil en mars.
