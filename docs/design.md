# cdiff — design notes

> Early design notes kept for context. The README and `docs/architecture.md` are the source of truth for the current implementation; some sections here are exploratory.

> **Statut** : proposition v0.1 · 13 décembre 2026  
> **Nom de travail** : cdiff (anciennement SemanticDiff) — à sécuriser (voir §11.1)  
> **But de ce document** : figer le problème, le contrat, l'architecture et l'ordre de construction.  
> **État** : le cœur Rust est implémenté, ainsi que les couches CLI, HTTP et MCP. Le binaire s'appelle `cdiff` ; les crates internes restent `sd-*`. Voir [`README.md`](README.md) pour l'état réel et les mesures.

---

## 0. La décision en une page

**On construit** un binaire Rust, `cdiff`, qui compare deux versions de code et renvoie une liste de changements sémantiques — pas un patch. Il accepte deux fichiers ou deux révisions git, sans checkout. Il produit un JSON stable, déterministe, avec localisations, niveau de confiance et preuves.

**Le produit est le moteur `sd-engine`.** Le binaire `cdiff` est la façade locale ; l'API HTTP et le MCP partagent exactement le même moteur, le même contrat et le même schéma. Ce sont des adaptateurs de transport, pas des moteurs séparés. Autrement dit : **engine-first dans la logique, API-first dans le contrat**.

**MVP** : TypeScript/TSX, Python et Go ; fonctions, méthodes, classes, interfaces et types ; changements `rename`, `move`, `modify`, `add`, `remove` ; comparaison de révisions git et de worktree ; mode rapide sans index complet du repo ; benchmark sur 100 PRs.

**Hors MVP** : équivalence formelle, exécution de code, résumé LLM, support de tous les langages, historique commit par commit, remplacement de l'IDE.

**La thèse.** Le différenciateur n'est pas tree-sitter — tout le monde peut l'utiliser. C'est :

1. la qualité du matching (peu de faux positifs, mouvements et renommages crédibles) ;
2. la réduction de bruit *référence-aware* (un renommage ne doit pas transformer tous les appelants en « modifiés ») ;
3. un contrat JSON stable, versionné, utilisable par un agent ;
4. l'intégration locale/CI/agents, pas seulement un joli viewer ;
5. un benchmark reproductible qui prouve la promesse au lieu de l'affirmer.

**Le risque principal** : « sémantique » est un mot surpromis. On définit précisément ce qui est garanti, on expose la confiance et on ne cache jamais un doute. Un faux positif coûte plus cher qu'un faux négatif : le reviewer doit pouvoir faire confiance à la liste.

**Le chiffre du pitch.** « 412 lignes → 6 changements en 38 ms » est un cas *single-file à chaud*. On ne le promet pas pour un repo de 10 000 fichiers. Le benchmark sépare explicitement les scénarios fichier, PR et repo.

**Mesures du prototype** (release, warm, processus inclus, Apple Silicon) : 5,2 ms pour un petit fichier TS, 15,5 ms pour 1 080 LOC / 120 fonctions, 16,8 ms pour un petit diff git. Le single-file est sous la cible de 20 ms ; le repo reste dominé par le démarrage de git.

**Ordre de construction.** D'abord le contrat et le banc d'évaluation, puis une tranche verticale TypeScript, puis les autres langages et le matching fin, puis git, puis l'API, puis l'UI. L'UI ne doit pas précéder la justesse.

---

## 1. Le produit

### 1.1 Le pitch, reformulé

> **cdiff répond à une question : qu'est-ce qui a changé dans le contrat et le comportement du code, pas dans sa mise en forme ?**

Entrée : deux versions d'un fichier, ou deux révisions d'un repo.  
Sortie : une liste normalisée de changements, avec :

- le type de changement ;
- le symbole concerné ;
- l'ancienne et la nouvelle localisation ;
- la signature avant/après si elle change ;
- un score de confiance et les preuves du match ;
- des statistiques de bruit et de latence.

Ce n'est pas un renderer de diff. C'est un **extracteur de changements sémantiques** dont la sortie peut alimenter un agent, un reviewer, une CI ou un outil de code review.

### 1.2 Utilisateurs et cas d'usage

| Utilisateur | Situation | Question posée | Ce que cdiff apporte |
|---|---|---|---|
| Agent de codage | Il vient de faire un gros refactor | « Qu'est-ce que j'ai réellement changé ? » | Une liste compacte, filtrable, avec les zones à relire et les changements cassants |
| Reviewer humain | PR de 400 lignes, beaucoup de déplacement | « Où est le vrai risque ? » | 6 cartes au lieu de 400 lignes ; les mouvements et renommages sont repliés |
| CI | Une PR touche une API publique | « Est-ce que le contrat a changé ? » | Détection de signature, visibilité, breaking changes ; `--fail-on breaking` |
| Outil de code review | Il veut enrichir son interface | « Donne-moi une structure stable » | API JSON, schéma versionné, latence bornée |
| Agent de maintenance | Il doit migrer un symbole | « Qui appelle quoi, et qu'est-ce qui a bougé ? » | Moves, renommages, appels propagés, preuves |

**Le cas d'usage fondateur** : un agent produit un diff de 400 lignes après un refactor. Sans outil, il doit soit relire tout le diff, soit faire confiance au compilateur. Avec cdiff, il obtient :

```
6 changements sémantiques
  rename   fetchUser → getUser          src/api.ts
  move     validateEmail                src/utils.ts → src/auth.ts
  modify   login (signature)            src/api.ts
  ...
```

Il peut alors décider quels tests lancer, quels fichiers relire et quoi mettre dans la description de PR.

### 1.3 Pourquoi c'est intéressant — et pourquoi ce n'est pas automatique

**La demande est réelle.** Les agents génèrent des diffs de plus en plus gros. Les reviewers humains décrochent. Les agents eux-mêmes ont un budget de contexte limité : un diff ligne à ligne est un mauvais format pour décider. Un format « 6 changements + zones » est plus utile qu'un patch de 400 lignes.

**Pourquoi pas un LLM ?** Un LLM peut résumer un diff, mais il est lent, cher, non déterministe et peut inventer un changement. Ici, le LLM est un **client** de l'outil, pas le moteur. cdiff fournit la vérité structurelle ; l'agent s'en sert pour décider et rédiger.

**Mais l'espace n'est pas vide.** Il faut le savoir avant d'investir :

| Outil | Ce qu'il fait | Ce qu'il ne fait pas (ou mal) pour notre cas |
|---|---|---|
| `git diff` | Diff ligne à ligne, universel, rapide | Aucune notion de symbole, de move ou de renommage |
| [Difftastic](https://github.com/Wilfred/difftastic) | Diff structurel basé sur tree-sitter, avec sortie [JSON](https://man.archlinux.org/man/difft.1.en.raw) | Reste au niveau syntaxique ; pas de modèle de symboles, pas d'API hébergée, pas de notion de contrat |
| [SemanticDiff](https://semanticdiff.com/vscode/) | Extension VS Code / GitHub App language-aware, détecte les moves et refactorings | Produit proche, orienté IDE/GitHub App ; l'angle « API/agent-native + git ranges » reste à valider |
| [RefactoringMiner](https://github.com/tsantalis/RefactoringMiner) | Détection de refactorings, très riche, orienté Java | Pas un service multi-langage léger ; pas le bon outil pour un agent TS/Python/Go |
| [sigil-diff](https://pypi.org/project/sigil-diff/) | Fingerprinting structurel et diff d'entités, bindings Python d'un moteur Rust | Brique technique proche ; pas le contrat/API/benchmark qu'on vise |
| GumTree | Diff d'AST, recherche | Pas un produit API clé en main |
| DiffiCat | D'après nos recherches, diff visuel de sites web | Ne couvre pas le diff de code |

**Conséquence stratégique.** On ne gagne pas en refaisant « un plus joli diff ». On gagne si :

- le résultat est **fiable** (peu de faux positifs, confiance explicite) ;
- l'entrée est **un repo git entre deux commits**, pas seulement deux fichiers ;
- la sortie est **un contrat stable** pour les agents, pas une sortie console ;
- le **benchmark** est publiable et reproductible ;
- l'expérience locale est **immédiate** (un binaire, pas un SaaS obligatoire).

La phrase « il n'existe pas d'API hébergée avec un schéma JSON stable » doit être vérifiée avant d'être utilisée comme argument commercial. Le paysage bouge vite. La bonne thèse à défendre est : **« l'API de diff sémantique pour agents et CI, avec des garanties de contrat et de latence »**, pas « personne ne l'a fait ».

### 1.4 Non-goals

- **Pas d'équivalence formelle.** On ne prouve pas que deux programmes sont équivalents. On normalise la structure, les identifiants locaux, les commentaires et l'ordre des déclarations, puis on compare. C'est du *structural + reference-aware*, pas du *semantic equivalence* au sens mathématique.
- **Pas d'exécution de code.** On ne lance ni build, ni tests, ni typechecker. Ce serait lent, dangereux et dépendant de l'environnement.
- **Pas un remplacement du diff IDE.** On produit une couche au-dessus ; l'IDE peut afficher les deux.
- **Pas de résumé LLM dans le cœur.** Le cœur doit être déterministe, testable et pas cher. Un étage d'explication optionnel pourra venir après.
- **Pas tous les langages au lancement.** Trois langages bien faits valent mieux que quinze approximatifs.
- **Pas un mineur d'historique.** On compare deux points ; on ne reconstruit pas chaque refactoring intermédiaire.

---

## 2. L'expérience cible

### 2.1 CLI

Le CLI est le produit local. Il doit être utilisable en une ligne, sans daemon, sans configuration.

```bash
# Dans un repo : HEAD -> arbre de travail
cdiff

# Index seulement
cdiff --staged

# Une révision -> arbre de travail
cdiff HEAD~1

# Range, ou merge-base de PR
cdiff main...HEAD

# Deux fichiers
cdiff diff --old old.ts --new new.ts --language typescript

# Sortie machine compacte, pour un agent
cdiff --format toon --base origin/main

# Sortie JSON complète
cdiff --format json --from HEAD~20 --to HEAD
```

Sortie texte par défaut :

```
6 semantic changes · 4 files · 412 lines → 38 ms

  rename   function   fetchUser → getUser              src/api.ts:12
  move     function   validateEmail                     src/utils.ts:4 → src/auth.ts:8
  modify   function   login                             src/api.ts:31
             signature  login(email: string)
                     → login(email: string, remember: boolean)
  ...
```

Règles :

- **stdout = résultat**, **stderr = diagnostics**. Un agent peut parser stdout sans être pollué.
- Pas de couleur si `--no-color` ou si stdout n'est pas un TTY.
- Ordre de sortie déterministe (fichier, ligne, type, symbole).
- Exit codes stables :
  - `0` : succès, changements ou non ;
  - `1` : `--fail-on` déclenché ;
  - `2` : requête/arguments invalides ;
  - `3` : entrée illisible ou non supportée ;
  - `4` : erreur interne ;
  - `5` : limite dépassée (taille, timeout).

### 2.2 API

L'API est une façade. Elle ne contient aucune logique de parsing ni de matching. Elle :

1. authentifie et limite ;
2. valide la requête ;
3. prépare un dossier de travail si nécessaire ;
4. exécute le binaire avec un timeout et des limites ;
5. valide la réponse ;
6. renvoie le JSON.

Deux modes :

- **Local sidecar** : `cdiff-api --host 127.0.0.1 --port 8787`. C'est un binaire séparé, qui appelle `sd-engine` et accepte un chemin de repo local. C'est le mode le plus utile pour les coding agents.
- **Hébergé** : pas de chemins locaux ; le repo est cloné/fetché par l'API dans un espace éphémère, avec cache de repos. C'est le mode SaaS.

Un seul endpoint principal :

```http
POST /v1/diff
Content-Type: application/json
```

Le corps accepte une source `inline` ou `git` (voir §6.1). La réponse est identique dans les deux cas.

### 2.3 Intégration agents

Le CLI et l'API sont déjà utilisables par un agent, mais l'expérience cible ajoute :

- **MCP server** : `cdiff-mcp` (stdio) expose `diff_files`, `diff_repo`, `explain_change`. C'est un wrapper mince qui appelle `cdiff`, comme l'API. L'agent appelle un outil, pas un shell.
- **GitHub Action** : commente la PR avec le résumé sémantique et échoue sur breaking change.
- **npm wrapper** : `npx @cdiff/cli` installe le bon binaire de plateforme, comme esbuild.
- **Bibliothèque Python/TS** : wrapper mince autour du binaire, pas une réimplémentation.
- **TOON** : `--format toon` (alias `--format agent`) produit une vue tabulaire compacte, pensée pour les prompts. Sur les fixtures, le passage JSON → TOON réduit d'environ 80 % les tokens (avec une projection compacte, pas seulement la syntaxe).

Le contrat pour un agent doit être :

```json
{
  "tool": "diff_repo",
  "arguments": {
    "repo": ".",
    "from": "origin/main",
    "to": "HEAD",
    "min_confidence": 0.8
  }
}
```

et la réponse doit tenir dans quelques kilo-octets, pas dans un patch complet.

### 2.4 Demo UI

Une page, deux colonnes :

```
┌──────────────────────────────────────────────────────────────────────┐
│  412 lignes de diff  →  6 changements sémantiques  ·  38 ms          │
├────────────────────────────────┬─────────────────────────────────────┤
│  git diff                      │  changements sémantiques            │
│  ─────────────────────────     │  ───────────────────────────────    │
│  - fetchUser(...)              │  [rename]  fetchUser → getUser      │
│  + getUser(...)                │  [move]    validateEmail            │
│  ... 400 lignes ...            │  [modify]  login (signature)        │
│                                │  [add]     ...                      │
│                                │                                     │
│  [voir le diff brut]           │  clic → surligne les deux côtés     │
└────────────────────────────────┴─────────────────────────────────────┘
```

Le « wow » est double :

- **visuel** : 6 cartes au lieu de 400 lignes ;
- **chiffré** : réduction de bruit et latence mesurées.

La démo doit utiliser un **fixture réel** avec des chiffres réels. Pas de faux « 38 ms » codé en dur.

---

## 3. Architecture

### 3.1 Principe : un cœur, deux façades

```
                    ┌─────────────────────────┐
                    │   cdiff CLI     │
                    │   (Rust, clap)          │
                    └────────────┬────────────┘
                                 │
┌──────────────────┐   ┌─────────▼──────────┐   ┌──────────────────┐
│  HTTP API        │──▶│  cdiff     │◀──│  MCP server      │
│  (façade mince)  │   │  core binary       │   │  (optionnel)     │
└──────────────────┘   └─────────┬──────────┘   └──────────────────┘
                                 │
              ┌──────────────────┼──────────────────┐
              ▼                  ▼                  ▼
        file source        git source          cache
        (deux fichiers)    (deux révisions)    (modèles extraits)
```

**Règle d'architecture** : l'API ne linke pas le moteur. Elle exécute le binaire. C'est ce qui garantit que le comportement local et le comportement hébergé sont identiques, et que le binaire reste le produit.

Le CLI et l'API partagent :

- le même schéma JSON ;
- les mêmes règles de matching ;
- les mêmes limites ;
- la même version de grammaires ;
- les mêmes exit codes.

### 3.2 Pourquoi Rust

- tree-sitter est natif, rapide, et bien supporté en Rust ;
- binaire statique unique, facile à distribuer (macOS, Linux, éventuellement Windows) ;
- pas de runtime, pas de dépendance Python/Node sur la machine cible ;
- parallélisme data-parallel simple avec `rayon` ;
- sérialisation stable avec `serde` + JSON Schema généré ;
- mémoire maîtrisée pour les gros repos.

Alternatives :

| Langage | Avantage | Inconvénient pour ce projet |
|---|---|---|
| Go | Déploiement simple, écosystème correct | tree-sitter via cgo, GC, moins bon contrôle mémoire |
| Python | Prototypage rapide, bindings tree-sitter | Distribution lourde, perf et parallélisme limités |
| Node/TS | Écosystème agents/UI | Addons natifs, packing, perf moins prévisible |

Si l'équipe est 100 % TypeScript, on peut garder l'API et l'UI en TS, mais le cœur doit rester un binaire natif.

### 3.3 Découpage

Workspace Cargo :

| Crate | Rôle | Ne dépend pas de |
|---|---|---|
| `sd-core` | Modèle sémantique, normalisation, matching, schéma JSON | CLI, API, MCP |
| `sd-lang` | Adaptateurs tree-sitter TS/TSX, Python, Go | CLI, API, MCP |
| `sd-git` | Connexion git : raw diff, cat-file batch, worktree/index | CLI, API, MCP |
| `sd-engine` | Orchestration partagée : requêtes inline/git, parsing, stats, commit | CLI, API, MCP |
| `sd-format` | Formatters JSON, TOON, texte | Git, CLI, API |
| `sd-cli` | Couche CLI (`clap`), transport uniquement | Git, parsing |
| `sd-http` | Couche HTTP (`axum`), mêmes paramètres, gzip | Git, parsing |
| `sd-mcp` | Couche MCP stdio, mêmes outils | Git, parsing |

La règle : `sd-engine` est le seul orchestrateur ; `sd-cli`, `sd-http` et `sd-mcp` ne font que traduire leur transport et appeler `sd-engine` + `sd-format`. Ils ne contiennent ni parsing, ni logique git, ni matching. La frontière est vérifiable par `cargo tree`.

Binaires produits :

- `cdiff` : CLI + mode `rpc` + version. C'est une façade fine sur `sd-engine`.
- `cdiff-api` : façade HTTP, qui appelle `sd-engine`.
- `cdiff-mcp` : façade MCP, qui appelle `sd-engine`.

### 3.4 Flux d'une requête

```
1. La couche (CLI, HTTP ou MCP) reçoit ses paramètres
2. Elle construit un DiffRequest
3. Elle appelle Engine::execute (sd-engine)
4. L'engine résout la source, parse, matche, classifie
5. La couche choisit le formatter (JSON/TOON/texte)
6. Elle écrit la réponse sur son transport
```

Pour le mode `rpc`, la même requête passe par stdin/stdout ; c'est une variante de transport, pas une seconde implémentation.

Le mode `rpc` reste disponible comme **contrat de processus** :

```bash
cdiff rpc --request - --quiet < request.json > response.json
```

- `stdin` : un objet JSON de requête.
- `stdout` : exactement un objet JSON de réponse, rien d'autre.
- `stderr` : logs et diagnostics.

L'API HTTP et le serveur MCP appellent directement `sd-engine` (même bibliothèque que le binaire), pas le processus. C'est le même code, sans duplication, et sans surcoût de spawn. Le mode `rpc` reste utile pour les intégrations qui veulent une isolation par processus ou un binaire distribué.

### 3.5 Versionnement

- Le binaire expose `cdiff version --json` : version, commit, versions de grammaires, version de schéma.
- L'API vérifie la compatibilité majeure au démarrage.
- Le schéma est versionné (`schema_version: "1.0"`).
- Les ajouts de champs sont autorisés dans une même majeure ; les clients doivent ignorer les champs inconnus.
- Les suppressions, renommages de champs et changements d'enum sont des breaking changes de schéma.

---

## 4. Le moteur sémantique

C'est le cœur du projet. Tout le reste est de la plomberie.

### 4.1 Pipeline

```
Source
  │
  ├─▶ résolution (fichiers ou objets git)
  │
  ├─▶ détection de langage
  │
  ├─▶ parse tree-sitter
  │
  ├─▶ extraction du modèle (symboles, signatures, imports, docs)
  │
  ├─▶ normalisation (AST, identifiants locaux, ordre, références)
  │
  ├─▶ index + matching (exact, fuzzy, move, rename)
  │
  ├─▶ raffinement référence-aware
  │
  ├─▶ classification + réduction de bruit
  │
  └─▶ sérialisation déterministe
```

Les fichiers sont parsés en parallèle. Le matching est global mais décomposé en composantes connexes pour rester parallélisable.

### 4.2 Modèle de symboles

Pour chaque fichier :

```
FileUnit {
  path, language, oid, content_hash,
  parse_quality,
  symbols: Vec<Symbol>,
  imports: Vec<Import>,
  diagnostics: Vec<Diagnostic>
}
```

Pour chaque symbole :

| Champ | Contenu |
|---|---|
| `id` | Identifiant interne stable dans la révision (hash de `kind` + `qualified_name` + index d'overload) |
| `kind` | `function`, `method`, `class`, `interface`, `type_alias`, `struct`, `enum`, `const`, `var`, `module`, `field` |
| `name` | Nom simple |
| `qualified_name` | Nom qualifié dans le fichier (`Class.method`, `package.Func`, etc.) |
| `parent` | Symbole parent (classe, module, fonction imbriquée) |
| `signature` | Paramètres, retour, génériques, modifiers, decorators, receiver |
| `body` | Hashes et features du corps |
| `docs` | Docstring/commentaire de doc attaché, normalisé |
| `modifiers` | `export`, `public`, `private`, `static`, `async`, etc. |
| `range` | Ligne/colonne de début et de fin |
| `children` | Symboles imbriqués (méthodes, fonctions internes) |

Signature :

```
Signature {
  params: [{ name, type, optional, default, variadic, destructured }],
  returns: Option<Type>,
  generics: [...],
  modifiers: [...],
  decorators: [...],
  receiver: Option<Type>,       // Go
  is_async: bool,
  visibility: Option<...>,
  normalized_hash: Hash
}
```

Corps :

```
Body {
  ast_hash,             // hash Merkle du corps normalisé
  body_hash,            // hash alpha-renommé, pour l'équivalence structurelle
  token_shingles,       // pour la similarité fuzzy
  subtree_hashes,       // multiset de sous-arbres
  calls,                // noms/ids des symboles appelés
  control_flow_shape,
  loc
}
```

**Point important** : on ne garde pas le CST tree-sitter après extraction. On garde un modèle compact, ce qui permet de mettre en cache et de libérer la mémoire.

### 4.3 Normalisation

Le but est de faire disparaître le bruit qui n'a pas de sens pour un reviewer, sans faire disparaître les vrais changements.

**Ignorés (bruit) :**

- espaces, indentation, retours à la ligne ;
- style de guillemets (mais pas le contenu des chaînes) ;
- commentaires non-doc ;
- ordre des déclarations au niveau module/classe (hash en multiset) ;
- noms des variables locales (alpha-renaming) ;
- alias d'import sans effet ;
- réordonnancement d'imports.

**Conservés (sémantique) :**

- valeurs littérales (nombres, chaînes, booléens) ;
- ordre des statements dans un corps ;
- appels et références ;
- types, paramètres, valeurs par défaut ;
- décorateurs/attributs ;
- visibilité et modifiers ;
- docstrings/commentaires de doc ;
- imports réellement ajoutés/supprimés.

**Alpha-renaming local.** Dans un corps de fonction, chaque binding local reçoit un nom canonique (`$v0`, `$v1`, …) selon sa portée. Deux corps qui ne diffèrent que par le nom d'une variable locale ont donc le même `body_hash`. C'est ce qui permet de dire « ce refactor est équivalent » sans mentir sur le reste.

**Ordre des déclarations.** Au niveau d'un module ou d'une classe, l'ordre des méthodes/fonctions n'est généralement pas sémantique. On hashe en multiset. À l'intérieur d'un corps, l'ordre compte.

**Références.** Dans un premier temps, les références sont normalisées par nom. Dans un second temps, après le matching des déclarations, on remplace les noms par des identifiants canoniques `old_id → new_id`. C'est ce qui évite qu'un renommage de fonction marque tous ses appelants comme « modifiés ».

**Différences de langage à respecter :**

- **Python** : le nom d'un paramètre fait partie du contrat (appels par mot-clé). Renommer un paramètre peut être breaking.
- **TypeScript** : le nom d'un paramètre n'est pas utilisé à l'appel ; seul le type/ordre compte.
- **Go** : le receiver et le type de retour font partie de la signature ; les noms de paramètres ne sont pas un contrat d'appel.
- **TypeScript overloads** : grouper les signatures multiples sous un même symbole ; ne pas produire trois « add ».
- **Python decorators** : un décorateur qui change le comportement (ex. `@property`, `@staticmethod`, `@app.route`) doit apparaître dans la signature.
- **Go generics** : inclure les type parameters.
- **TSX/JSX** : le parseur doit gérer les composants et les expressions JSX sans casser l'extraction.

**Pourquoi tree-sitter, et pas un compilateur ou un language server ?** tree-sitter est rapide, tolérant aux erreurs, sans build ni configuration de projet. Il ne fournit en revanche ni types, ni résolution de symboles, ni graphe d'appels : c'est à nous de construire une table de symboles légère. Un language server serait plus précis sur les références cross-file, mais il est stateful, lent à démarrer, dépendant de l'environnement, et impossible à faire tourner de façon fiable sur un repo arbitraire dans une API. Pour le MVP, tree-sitter + heuristiques + deep mode est le bon compromis. Une intégration LSP/SCIP pourra améliorer la résolution de références plus tard, sans changer le contrat.

**Qualité de parse.** tree-sitter est tolérant aux erreurs, parfois trop. Si un fichier contient des nœuds `ERROR` ou `MISSING` :

- on continue si l'extraction reste plausible ;
- on marque `parse_quality: "degraded"` ;
- on plafonne la confiance des changements du fichier ;
- on émet un warning ;
- on ne prétend jamais « aucun changement » sur un fichier mal parsé.

### 4.4 Matching

Le matching est le problème central. On veut apparier les symboles de l'ancienne version avec ceux de la nouvelle, y compris quand le nom, le fichier ou le parent a changé.

**Pipeline de matching :**

| Étape | Entrée | Méthode | Sortie |
|---|---|---|---|
| 0. Fichiers | Chemins + blobs | Git rename detection + similarité de contenu | Paires de fichiers, ajouts, suppressions |
| 1. Exact | Symboles | Hash complet identique (kind + signature + body + docs) | Symboles inchangés |
| 2. Corps exact | Symboles restants | `body_hash` identique | Candidats rename/move |
| 3. Fuzzy | Symboles restants | Similarité multi-signaux + index inversé | Candidats |
| 4. Assignment | Graphe de candidats | Matching biparti par composante | Paires |
| 5. Références | Paires | Normalisation `old_id → new_id`, recalcul des hashes | Paires raffinées |
| 6. Résidu | Non appariés | Aucun match au-dessus du seuil | `add` / `remove` |

**Génération de candidats.** On ne compare pas tous les symboles entre eux (O(n²)). On utilise :

- index exact par `body_hash` ;
- index inversé de shingles de tokens (ou MinHash/LSH) ;
- index par multiset de sous-arbres ;
- filtre par `kind` ;
- filtre par ratio de taille (`0.5 ≤ len(old)/len(new) ≤ 2.0`) ;
- filtre par langage.

**Score de similarité.** Deux modèles, car un renommage a par définition un nom différent :

```
identity_score =
    0.40 * body_similarity
  + 0.20 * signature_similarity
  + 0.15 * call_similarity
  + 0.10 * scope_similarity
  + 0.10 * name_similarity
  + 0.05 * size_similarity

refactor_score =
    0.45 * body_similarity
  + 0.20 * signature_similarity
  + 0.15 * call_similarity
  + 0.10 * scope_similarity
  + 0.05 * size_similarity
  + 0.05 * neighborhood_similarity
```

Le score final est le max des deux, avec des contraintes :

- `refactor_score ≥ 0.72` **et** `body_similarity ≥ 0.60` pour un rename/move ;
- `body_hash` identique ⇒ confiance ≥ 0.97, sauf ambiguïté ;
- un symbole ne peut être apparié qu'une fois ;
- les égalités parfaites (deux fonctions identiques) sont départagées par fichier, scope, nom, voisinage ; si l'ambiguïté persiste, on baisse la confiance et on marque `ambiguous`.

**Assignment.** Pour chaque composante connexe du graphe de candidats (souvent petite), on résout un matching biparti de poids maximal. En pratique :

- d'abord les matches exacts uniques ;
- puis les « mutual best » ;
- puis un algorithme hongrois ou un augmenting path sur la composante restante.

On évite ainsi un hongrois global O(n³) sur 10 000 symboles.

**Ambiguïté.** Si deux fonctions sont strictement identiques (copier-coller, générique), on ne peut pas savoir laquelle est « la même ». On choisit la meilleure paire selon le contexte, on expose `confidence < 0.9` et `evidence: ["ambiguous_candidates"]`. On ne ment pas.

### 4.5 Classification et réduction de bruit

Un match ne suffit pas : il faut décider quel **type** de changement raconter.

**Règles de précédence :**

| Situation | Type principal | Attributs |
|---|---|---|
| Même nom, même corps, même signature | *aucun changement* | — |
| Nom changé, corps/signature identiques | `rename` | — |
| Fichier ou parent changé, nom identique, corps/signature identiques | `move` | — |
| Fichier/parent changé **et** nom changé, corps/signature identiques | `move` | `renamed_from` |
| Fichier/parent changé **et** corps/signature changés | `move` | `aspects`, éventuellement `renamed_from` |
| Corps/signature changés, nom identique | `modify` | `aspects` |
| Corps/signature changés **et** nom changé | `modify` | `renamed_from` |
| Symbole absent avant | `add` | — |
| Symbole absent après | `remove` | — |

Un changement de nom + de corps n'est **pas** compté deux fois. C'est un `modify` avec `renamed_from`. Un move + rename est un `move` avec `renamed_from`. Un move + modification est un `move` avec `aspects` : le déplacement reste l'événement structurel principal, et la modification est attachée. Exception : si le déplacement du conteneur est déjà rapporté comme move de fichier ou de parent, l'enfant qui change est un `modify` avec `moved_with_file`/`moved_with_parent`. Le nombre de « changements sémantiques » reste honnête.

**Réduction de bruit — les règles qui font la différence :**

1. **Move collapse.** Si un fichier entier est déplacé, on ne rapporte pas ses 50 fonctions comme 50 moves. On rapporte un changement de fichier (`file_changes`, type `move`) et on supprime les moves enfants. Si une classe est déplacée avec ses méthodes, même logique. Les symboles enfants qui changent **aussi** ne sont pas des `move` : ce sont des `modify` avec `attributes.moved_with_file` ou `attributes.moved_with_parent`. Un `move` de symbole ne représente qu'un changement de fichier/parent qui n'est pas déjà expliqué par un move de fichier ou de parent.
2. **Réordonnancement = pas un move.** Déplacer une fonction dans le même fichier et le même scope n'est pas un changement sémantique. Seul un changement de fichier ou de parent compte.
3. **Rename propagation.** Si `fetchUser` devient `getUser` et que les 12 appelants sont mis à jour, on rapporte **un** rename, pas 12 modifications d'appelants. Les corps sont re-normalisés avec la table `old_id → new_id`.
4. **Renommages locaux ignorés par défaut.** Renommer `tmp` en `result` dans une fonction n'est pas un changement sémantique. On le normalise. Option `--include-local-renames` pour les curieux.
5. **Imports séparés.** Les imports sont dans `dependency_changes`, pas dans les changements de symboles. Sinon, un refactor qui met à jour 20 imports gonfle le compteur.
6. **Docs.** Un changement de docstring est un `modify` avec `aspects: ["docs"]`, pas un changement de corps. Les commentaires non-doc sont ignorés.
7. **Formatage seul = 0 changement.** C'est un test de non-régression obligatoire.

**Breaking changes.** Pour la CI et les agents, on ajoute `attributes.breaking: true` quand :

- une fonction/méthode publique change de signature (paramètre ajouté sans défaut, type changé, retour changé) ;
- un symbole public est supprimé ou renommé ;
- la visibilité passe de public à privé ;
- un champ/type public change ;
- en Python, un paramètre est renommé (appel par mot-clé).

C'est language-specific et conservateur. Mieux vaut un faux « breaking » qu'un faux « safe ».

**Sévérité.** On peut exposer `attributes.severity: "info" | "warning" | "breaking"` pour trier. Le calcul est déterministe, basé sur les règles ci-dessus, pas sur un LLM.

### 4.6 Confiance et preuves

Chaque changement porte :

```json
{
  "confidence": 0.97,
  "evidence": ["body_hash_equal", "different_file", "signature_equal"]
}
```

Les preuves sont des chaînes stables, énumérables :

- `body_hash_equal`
- `body_hash_similar`
- `signature_equal`
- `signature_changed`
- `same_name`
- `name_changed`
- `same_file`
- `different_file`
- `same_parent`
- `different_parent`
- `call_graph_overlap`
- `type_body_changed`
- `doc_changed`
- `visibility_changed`
- `new_symbol`
- `removed_symbol`
- `ambiguous_candidates`
- `parse_degraded`
- `references_propagated`
- `signature_propagated`
- `parent_mapped`

**Calibration.** Les scores bruts ne sont pas des probabilités. On les calibre sur le corpus de benchmark (precision/recall par bucket). L'API expose le score brut et `confidence_bucket: "high" | "medium" | "low"`. Les clients peuvent filtrer à `0.8` sans comprendre la formule.

**Politique par défaut.** `min_confidence = 0.70`. Les matches exacts sont à 0.99. Les fuzzy douteux sont exclus ou marqués. Un changement non listé est préférable à un changement inventé.

### 4.7 Justesse : ce que « sémantique » veut dire

On définit le contrat ainsi :

> cdiff détecte les changements de **déclarations**, de **signatures**, de **corps normalisés**, de **références** et de **docs** entre deux versions, après suppression du bruit de formatage, de nommage local et d'ordre des déclarations. Il ne prouve pas l'équivalence comportementale.

Cette définition doit être écrite dans le README et dans l'API. Elle évite le procès en surpromesse.

**Invariant de couverture.** Pour chaque ligne modifiée par le diff textuel, on doit pouvoir dire :

- elle est couverte par un changement sémantique ;
- ou elle appartient à une catégorie ignorée (formatage, commentaire, import réordonné, etc.).

Si une ligne change et qu'aucune explication n'existe, on émet un warning `unexplained_change`. C'est le filet de sécurité contre les parseurs qui « oublient » du code. On ne renvoie pas silencieusement « 0 changement » sur un fichier incompris.

**Tests de justesse :**

- **Golden tests** : un fixture par cas (formatage, rename local, rename de fonction, move, move+rename, signature, docs, imports, méthode de classe, overloads, decorators, parse error).
- **Property tests** : appliquer du formatage aléatoire, du renommage local aléatoire, du réordonnancement de déclarations → toujours 0 changement.
- **Mutation tests** : appliquer des transformations sémantiques connues → au moins le changement attendu, au bon endroit.
- **Couverture** : vérifier l'invariant ci-dessus sur le corpus.
- **Fuzzing** : entrées bizarres (fichiers tronqués, Unicode, CRLF, mix tabs/spaces) → pas de panic, warning propre.
- **Cross-language** : mêmes scénarios pour TS, Python, Go.

### 4.8 Exemple de lecture

Refactor :

- `fetchUser` renommé `getUser` dans `src/api.ts` ;
- `validateEmail` déplacé de `src/utils.ts` vers `src/auth.ts` ;
- `login` gagne un paramètre `remember` ;
- l'interface `Session` gagne un champ ;
- `refreshSession` est ajouté dans `src/auth.ts` ;
- `legacyLogin` est supprimé de `src/api.ts`.

Sortie attendue : 6 changements, pas 400 lignes. Les appelants de `fetchUser` ne sont pas des `modify` : le rename est propagé. L'ajout du fichier `src/auth.ts` apparaît dans `file_changes`, pas dans les 6 changements de symboles.

C'est exactement la démonstration du pitch. L'exemple complet et valide est dans [`examples/response.json`](examples/response.json).

---

## 5. Git

### 5.1 Révisions

Le binaire doit accepter :

```bash
--repo /path/to/repo
--from <rev>
--to <rev>
```

`<rev>` peut être un SHA, une branche, un tag, `HEAD~10`, `origin/main`, etc. On résout avec `git rev-parse`.

Modes :

- **Range explicite** : `from` et `to` sont comparés tels quels.
- **Merge-base** : `--merge-base` calcule `merge-base(from, to)` et compare à `to`. C'est le mode PR naturel (`main...feature`).
- **Worktree** : `--to WORKTREE` compare un commit à l'arbre de travail, y compris les modifications non commitées.
- **Index** : `--to INDEX` pour le staging (phase 2).
- **Merge commits** : premier parent par défaut ; `--parent N` pour choisir. On documente.

On compare **les deux extrémités**. Si l'utilisateur donne 50 commits, on ne raconte pas les 50 états intermédiaires ; on compare l'état initial et l'état final. C'est ce que veut dire « entre deux commits, même éloignés ». Un mode `--history` pourra plus tard produire une chronologie, mais ce n'est pas le MVP.

Si la range contient **exactement un commit**, le champ `commit` de la réponse expose son SHA. Pour une range multi-commits, aucun commit unique n'est attribué : il faudra `--history`.

### 5.2 Lecture sans checkout

On ne fait pas de `git checkout`. On lit les objets :

- `git ls-tree -r -z <rev>` pour lister les fichiers et leurs OIDs ;
- `git cat-file --batch` pour lire les blobs par OID ;
- `git diff-tree -r --raw -z -M -C <from> <to>` pour la liste des fichiers changés, avec détection de rename/copy ;
- `git diff --numstat` pour les statistiques de lignes ;
- `git diff -U0` pour compter les hunks.

Avantages :

- pas de working tree sale ;
- pas de checkout de 10 000 fichiers ;
- déterministe ;
- fonctionne sur un bare repo ;
- fonctionne avec les worktrees et les clones peu profonds (si les objets existent).

**Pourquoi le git système plutôt que libgit2 ?** Le git système gère déjà les cas tordus : SHA-256, worktrees, submodules, replacements, shallow clones. `git cat-file --batch` amortit le coût de spawn. On garde une abstraction `GitSource` pour pouvoir passer à `gix` plus tard si le profiling le justifie.

### 5.3 Fast mode vs deep mode

**Fast mode (défaut).** On ne parse que les fichiers modifiés, dans leurs versions ancienne et nouvelle.

Pourquoi c'est suffisant pour les moves : un symbole qui se déplace de A vers B modifie **forcément** A et B. Donc les deux fichiers sont dans le diff. Un move vers un nouveau fichier implique un ajout et une modification. Un rename de fichier implique l'ancien et le nouveau chemin. On n'a donc pas besoin de parser tout le repo pour détecter les moves et renommages de symboles.

**Deep mode (`--mode deep`).** On indexe tout le repo aux deux révisions pour :

- résoudre les références cross-file ;
- propager les renommages vers les appelants ;
- calculer un graphe d'impact ;
- détecter les dépendances.

Deep mode est plus lent, mais le cache par blob permet de ne parser que ce qui a changé. C'est le mode à utiliser pour une analyse de PR complète ou un agent qui veut le contexte.

**Auto mode (`--mode auto`).** Fast par défaut. Deep uniquement si le repo est de taille modérée (moins de 20 000 fichiers) **et** que la requête demande la propagation des références (`--include-references`) ou touche un grand nombre de fichiers (plus de 200). Sinon, fast. En cas de doute, fast : mieux vaut une réponse rapide avec un warning qu'un deep mode qui explose la latence.

### 5.4 Cache

Le cache est un accélérateur, pas une source de vérité.

- **Clé** : `(blob_oid, language, extractor_version, grammar_version, config_hash)`.
- **Valeur** : `FileUnit` sérialisé (modèle extrait, pas le CST).
- **Emplacement** : `$XDG_CACHE_HOME/cdiff/` ou `.cdiff/cache/` ; pour l'API, un volume partagé.
- **Invalidation** : version d'extracteur ou de grammaire.
- **Écriture atomique** : fichier temporaire + rename ; pas de cache partiellement écrit.
- **Isolation** : en hébergé, cache par tenant. La clé par OID est content-addressed, donc un blob identique peut être réutilisé ; mais l'isolation tenant prime et les entrées ne sont jamais listées à travers les tenants.

Un cache hit doit être visible dans `stats.cache`. C'est aussi une métrique d'exploitation.

### 5.5 Cas limites

| Cas | Comportement |
|---|---|
| Clone shallow, objets manquants | Erreur claire avec suggestion `git fetch --unshallow` |
| Submodules | Ignorés par défaut ; warning |
| Git LFS | Détection du pointer, skip avec warning |
| Fichier binaire / non-UTF-8 | Skip avec warning |
| Fichier > 2 Mo | Skip par défaut, configurable |
| Fichiers générés (`@generated`, minified) | Exclus par défaut |
| `vendor/`, `node_modules/`, lockfiles | Exclus par défaut |
| Symlinks | Ignorés par défaut |
| CRLF / tabs | Normalisés pour le parse, lignes originales préservées |
| Merge commit | Premier parent par défaut |
| Repo SHA-256 | Géré par le git système |
| Fichier renommé + modifié | Détecté par git, puis matching de symboles |
| Copie de fichier | Détectée par `-C`, mais on ne la compte pas comme un move si le fichier original existe encore |

---

## 6. Contrat JSON

Le contrat est le produit. Il doit être stable, documenté et testé.

### 6.1 Requête

```json
{
  "source": {
    "type": "inline",
    "language": "typescript",
    "old": "export function fetchUser(id: string) { ... }",
    "new": "export function getUser(id: string) { ... }"
  },
  "options": {
    "mode": "fast",
    "min_confidence": 0.7,
    "include_local_renames": false,
    "include": ["src/**"],
    "exclude": ["**/*.test.ts"],
    "include_generated": false,
    "max_file_bytes": 2097152
  }
}
```

Source git :

```json
{
  "source": {
    "type": "git",
    "repo": ".",
    "from": "origin/main",
    "to": "HEAD",
    "merge_base": true
  },
  "options": {
    "mode": "fast",
    "min_confidence": 0.7
  }
}
```

Règles :

- `source.type` est obligatoire.
- `inline` exige `language`, `old`, `new`.
- `git` exige `repo`, `from`, `to`.
- `repo` peut être un chemin local (mode local uniquement) ou une URL (mode hébergé).
- Les options sont optionnelles ; les défauts sont documentés.
- Toute requête inconnue ou trop grosse est rejetée avant le spawn.

### 6.2 Réponse

```json
{
  "schema_version": "1.0",
  "engine": {
    "name": "cdiff",
    "version": "0.1.0",
    "grammars": {
      "typescript": "0.23",
      "python": "0.23",
      "go": "0.23"
    }
  },
  "language": "typescript",
  "mode": "fast",
  "changes": [
    {
      "id": "chg_7f3a",
      "type": "rename",
      "symbol_kind": "function",
      "name": "getUser",
      "old": {
        "file": "src/api.ts",
        "qualified_name": "fetchUser",
        "range": {"start_line": 12, "start_column": 1, "end_line": 18, "end_column": 2}
      },
      "new": {
        "file": "src/api.ts",
        "qualified_name": "getUser",
        "range": {"start_line": 12, "start_column": 1, "end_line": 18, "end_column": 2}
      },
      "confidence": 0.99,
      "evidence": ["body_hash_equal", "same_file", "same_parent", "name_changed"],
      "attributes": {}
    },
    {
      "id": "chg_91b2",
      "type": "move",
      "symbol_kind": "function",
      "name": "validateEmail",
      "old": {
        "file": "src/utils.ts",
        "qualified_name": "validateEmail",
        "range": {"start_line": 4, "start_column": 1, "end_line": 9, "end_column": 2}
      },
      "new": {
        "file": "src/auth.ts",
        "qualified_name": "validateEmail",
        "range": {"start_line": 8, "start_column": 1, "end_line": 13, "end_column": 2}
      },
      "confidence": 0.97,
      "evidence": ["body_hash_equal", "different_file"],
      "attributes": {}
    },
    {
      "id": "chg_4c1d",
      "type": "modify",
      "symbol_kind": "function",
      "name": "login",
      "old": {
        "file": "src/api.ts",
        "qualified_name": "login",
        "range": {"start_line": 31, "start_column": 1, "end_line": 40, "end_column": 2}
      },
      "new": {
        "file": "src/api.ts",
        "qualified_name": "login",
        "range": {"start_line": 31, "start_column": 1, "end_line": 42, "end_column": 2}
      },
      "confidence": 0.96,
      "evidence": ["signature_changed", "body_hash_similar", "same_file"],
      "attributes": {
        "aspects": ["signature", "body"],
        "breaking": true,
        "signature": {
          "before": "login(email: string): Promise<Session>",
          "after": "login(email: string, remember: boolean): Promise<Session>"
        }
      }
    }
  ],
  "file_changes": [],
  "dependency_changes": [],
  "summary": "3 semantic changes across 3 files (412 lines changed)",
  "stats": {
    "files_changed": 3,
    "lines_changed": 412,
    "diff_hunks": 37,
    "semantic_changes": 3,
    "latency_ms": 38,
    "timings": {
      "load_ms": 2,
      "parse_ms": 14,
      "match_ms": 18,
      "render_ms": 1
    },
    "cache": {"hit": true}
  },
  "warnings": []
}
```

> Exemple abrégé : 3 des 6 changements. L'exemple complet et validé par le schéma est dans [`examples/response.json`](examples/response.json).

**Sémantique des champs :**

- `changes` : changements de symboles. C'est ce que compte `stats.semantic_changes`.
- `file_changes` : ajout/suppression/rename/move de fichiers.
- `dependency_changes` : imports ajoutés/supprimés (pas les simples mises à jour de chemin).
- `old`/`new` : localisations. `null` pour un ajout/suppression.
- `range` : lignes et colonnes **1-based**, fin exclusive. Documenté.
- `confidence` : score calibré, pas une probabilité formelle.
- `evidence` : raisons stables, filtrables.
- `attributes` : détails spécifiques au type (`aspects`, `breaking`, `renamed_from`, `signature`, `propagated_references`).
- `summary` : anglais stable, pour les logs. L'UI localise.
- `commit` : SHA du commit, présent uniquement quand la range contient exactement un commit.
- `stats.lines_changed` : lignes ajoutées + supprimées selon git (ou Myers pour inline).
- `stats.diff_hunks` : nombre de hunks du diff textuel.
- `stats.latency_ms` : mesuré par le binaire, hors réseau.
- `warnings` : `{code, message, file?, symbol?}`.

**Pourquoi ne pas garder `lines: [12, 48]` du pitch ?** Parce que c'est ambigu : ancienne ou nouvelle version ? début et fin ? On expose `old.range` et `new.range`, ce qui est plus utile et plus stable. On peut ajouter un champ de compatibilité `lines` plus tard si un client en a besoin, mais ce n'est pas le contrat principal.

### 6.3 Types de changements

Enum stable :

| Type | Sens |
|---|---|
| `add` | Symbole présent uniquement dans la nouvelle version |
| `remove` | Symbole présent uniquement dans l'ancienne version |
| `rename` | Même symbole, nom changé, corps/signature inchangés |
| `move` | Même symbole, fichier ou parent changé |
| `modify` | Même symbole, signature/corps/docs/visibilité changés |

`modify.attributes.aspects` peut contenir : `signature`, `body`, `docs`, `visibility`, `type`, `decorators`. Le flag `attributes.breaking` est un booléen séparé.

`file_changes.type` : `add`, `remove`, `rename`, `move`. Pour les fichiers, `rename` = même répertoire, `move` = répertoire différent ; les deux sont repliés au niveau fichier.

### 6.4 Erreurs, limites, versionnement

Erreur :

```json
{
  "error": {
    "code": "PARSE_ERROR",
    "message": "Unable to parse src/foo.ts with the configured grammar",
    "details": {"file": "src/foo.ts", "line": 42}
  }
}
```

Codes :

- `INVALID_REQUEST`
- `UNSUPPORTED_LANGUAGE`
- `PARSE_ERROR`
- `GIT_ERROR`
- `REPO_TOO_LARGE`
- `FILE_TOO_LARGE`
- `TIMEOUT`
- `INTERNAL_ERROR`

Limites par défaut (configurables) :

| Limite | Valeur |
|---|---|
| Taille d'un fichier | 2 Mo |
| Fichiers par requête | 20 000 |
| Taille totale des blobs lus | 200 Mo |
| Timeout binaire | 30 s |
| Taille de réponse | 10 Mo |
| Concurrence API | à calibrer |

En hébergé, ces limites sont aussi des protections anti-abus. En local, elles sont des garde-fous.

**Versionnement** : `schema_version` en majeure.mineure. Les clients doivent tolérer les champs inconnus. Les enums sont extensibles : un client qui voit un type inconnu doit l'ignorer, pas crasher.

**Validation locale** :

```bash
npx ajv-cli@5 validate --spec=draft2020 \
  -s docs/schema/request-v1.schema.json \
  -d examples/request-inline.json -d examples/request-git.json

npx ajv-cli@5 validate --spec=draft2020 \
  -s docs/schema/response-v1.schema.json \
  -d examples/response.json
```

---

## 7. Benchmark

Le benchmark est un livrable, pas une case à cocher. C'est ce qui transforme le pitch en preuve.

### 7.1 Corpus

**100 PRs mergées** dans des repos open source, réparties :

- 35 TypeScript/TSX ;
- 35 Python ;
- 30 Go.

Critères de sélection :

- diff entre 200 et 2 000 lignes ;
- contient au moins un refactor plausible (rename, move, signature) ;
- licence permissive ;
- commits de base et de tête accessibles ;
- pas de submodule/LFS au niveau des fichiers touchés.

On stocke : `repo`, `base_sha`, `head_sha`, `pr_url`, `language`, `lines_changed`, `files_changed`, `license`.

**Pourquoi ces critères ?** Parce que le pitch parle de gros refactors, pas de diffs de 3 lignes. Mais on garde aussi un jeu de 20 PRs « no-op » (formatage, renommage local, réordonnancement) pour mesurer les faux positifs.

Le corpus est volontairement biaisé vers les refactors. Les chiffres de réduction de bruit ne sont pas une moyenne de tous les diffs ; ils décrivent le cas d'usage visé. On le dit dans le rapport.

### 7.2 Vérité terrain

100 PRs entièrement labellisées à la main est irréaliste au démarrage. On combine :

1. **Synthetic oracle (300 cas)** : on applique des transformations scriptées à du vrai code :
   - rename de fonction ;
   - move cross-file ;
   - move + rename ;
   - changement de signature ;
   - extraction de fonction ;
   - inline ;
   - renommage local ;
   - reformatage ;
   - réordonnancement ;
   - changement de docstring.
   Chaque transformation a une vérité exacte (type, symbole, fichier, lignes).
2. **Gold réel (30 PRs)** : deux annotateurs labellisent les changements au niveau symbole. On mesure l'accord inter-annotateurs. On résout les désaccords par discussion.
3. **Corpus non labellisé (70 PRs)** : utilisé pour la latence, le taux de parse, la réduction de bruit et la stabilité. Pas pour régler les seuils.

**Split** : 50 % dev / 50 % test pour le synthetic oracle. On ne tune jamais sur le test. On publie les splits.

### 7.3 Métriques

**Justesse :**

- precision / recall / F1 par type (`rename`, `move`, `modify`, `add`, `remove`) ;
- exact match au niveau symbole (bon nom, bon fichier, bon type) ;
- taux de faux positifs sur les cas no-op (doit être 0) ;
- taux de renommages propagés correctement (les appelants ne sont pas des `modify`) ;
- taux de `breaking` correctement classés ;
- couverture : % de lignes changées expliquées.

**Performance :**

- latence p50 / p95 / p99, cold et warm ;
- latence par langage et par taille ;
- mémoire peak ;
- taux de cache hit ;
- taux de parse réussi ;
- temps de spawn du binaire (important pour l'API).

**Bruit :**

- `semantic_changes / diff_hunks` ;
- `semantic_changes / lines_changed` ;
- taille de la sortie JSON vs taille du patch ;
- nombre de cartes UI vs nombre de hunks.

**Comparaison :**

- `git diff` : lignes, hunks, taille ;
- [Difftastic](https://github.com/Wilfred/difftastic) `--json` : nombre de sections/hunks, taille, latence ;
- éventuellement `git diff --color-moved` : lignes déplacées détectées, mais pas de sémantique.

On ne compare pas des choux et des carottes : on compare **le volume**, **la latence** et **la capacité à répondre à la question**. Difftastic est un excellent diff structurel, pas un extracteur de changements sémantiques.

### 7.4 Cibles

Ce sont des **objectifs**, pas des promesses. On les ajuste après mesure.

| Scénario | p50 | p95 |
|---|---|---|
| Fichier unique, 500 LOC, warm | ≤ 10 ms | ≤ 25 ms |
| Fichier unique, 5 000 LOC, warm | ≤ 30 ms | ≤ 70 ms |
| PR, 100 fichiers changés, fast | ≤ 300 ms | ≤ 900 ms |
| Repo 10 000 fichiers, deep, warm cache | ≤ 2 s | ≤ 5 s |
| API, fichier 500 LOC, incl. spawn | ≤ 25 ms | ≤ 60 ms |

Le « 38 ms » du pitch est cohérent avec un fichier unique de taille moyenne à chaud. Il ne l'est pas avec un repo entier. On l'assume et on explique.

**Cibles de justesse :**

- precision ≥ 0.95 sur `rename`/`move` ;
- recall ≥ 0.90 sur le synthetic oracle ;
- 0 faux positif sur les cas formatage/renommage local ;
- ≥ 99 % de parse réussi sur le corpus ;
- 100 % de déterminisme (même entrée ⇒ même sortie, hors latence).

### 7.5 Reproductibilité

- `bench/run.sh` : clone les repos aux SHAs pinnés, applique les transformations, lance le binaire, produit un JSON.
- `bench/report.html` : tableau et graphes.
- Machine de référence documentée (CPU, RAM, OS, version de git).
- Images Docker pour les runs CI.
- Résultats versionnés dans le repo (`bench/results/YYYY-MM-DD.json`).
- Aucun chiffre dans le README qui ne soit pas reproductible par le script.

**Anti-tuning** : le seuil de confiance et les poids sont réglés sur le split dev, validés sur le test. On publie les deux. Si le test est mauvais, on ne change pas le test.

---

## 8. Demo UI

### 8.1 Objectif

Montrer en 5 secondes :

> « 412 lignes de diff → 6 changements sémantiques, en 38 ms. »

Et permettre de vérifier que ce n'est pas un tour de magie : cliquer sur un changement montre les lignes correspondantes des deux côtés.

### 8.2 Écran

```
┌──────────────────────────────────────────────────────────────────────┐
│  cdiff               [PR #123 · owner/repo]        [GitHub] [API]    │
├──────────────────────────────────────────────────────────────────────┤
│  412 lignes  →  6 changements  ·  38 ms  ·  4 fichiers              │
│  [Tout] [Renames] [Moves] [Modifies] [Adds/Removes]  [confiance 0.7]│
├────────────────────────────────┬─────────────────────────────────────┤
│  git diff                      │  6 changements sémantiques          │
│  ─────────────────────────     │  ───────────────────────────────    │
│  12  - fetchUser(...)          │  ┌─────────────────────────────┐    │
│  13  + getUser(...)            │  │ rename  fetchUser → getUser │    │
│  ...                           │  │ src/api.ts:12  · 0.99       │    │
│                                │  └─────────────────────────────┘    │
│                                │  ┌─────────────────────────────┐    │
│                                │  │ move    validateEmail       │    │
│                                │  │ utils.ts → auth.ts  · 0.97  │    │
│                                │  └─────────────────────────────┘    │
│                                │  ...                                │
├────────────────────────────────┴─────────────────────────────────────┤
│  [Voir le diff brut]  [Copier le JSON]  [Comparer avec git diff]      │
└──────────────────────────────────────────────────────────────────────┘
```

### 8.3 Interactions

- Clic sur une carte → surligne l'ancienne et la nouvelle zone dans les deux éditeurs, scroll synchronisé.
- Filtre par type, fichier, confiance.
- Badge `breaking` visible.
- Tooltip « pourquoi ? » : preuves (`body_hash_equal`, `different_file`, etc.).
- Bouton « voir le bruit » : masque les cartes et affiche le diff brut, pour le contraste.
- Compteur de bruit : `412 lignes → 6 changements`.
- Mode « API live » : appelle l'endpoint avec le fixture courant ; sinon, données précalculées.

### 8.4 Stack

- Vite + React + TypeScript.
- CodeMirror 6 + `@codemirror/merge` pour la vue deux colonnes, ou Monaco si on veut les décorations plus riches.
- Shiki pour la coloration syntaxique si CodeMirror ne suffit pas.
- Tailwind ou CSS modules ; éviter le look « dashboard générique ».
- Déploiement statique (Vercel/Cloudflare Pages) + API séparée.

### 8.5 Données

- Un fixture réel, avec les deux versions des fichiers et la réponse JSON précalculée.
- Le JSON est généré par le binaire, pas écrit à la main.
- Les chiffres affichés viennent du JSON (`stats`), pas de constantes dans le composant.
- Un mode « charger un repo » plus tard, avec l'API locale.

### 8.6 Design

- L'information principale est le contraste **bruit vs signal**.
- Deux colonnes, beaucoup d'espace, typographie lisible, pas de gradients gratuits.
- Le chiffre `412 → 6` est le hero.
- Les cartes doivent être scannables en 2 secondes : type, symbole, fichier, confiance.
- Accessibilité : contraste, navigation clavier, pas de couleur seule pour le type.

---

## 9. Distribution, API hébergée, sécurité

### 9.1 Distribution

| Canal | Cible | Priorité |
|---|---|---|
| Binaire GitHub Releases | Tous | P0 |
| `cargo install cdiff` | Rust users | P1 |
| npm wrapper | Agents JS/TS | P0 |
| Docker image | CI/API | P0 |
| GitHub Action | PR review | P1 |
| MCP server | Agents | P1 |
| Homebrew | macOS | P2 |

Le binaire doit être **self-contained** : pas de Python, pas de Node, pas de dépendance runtime. Les grammaires tree-sitter sont compilées dedans.

### 9.2 API hébergée

- Conteneur stateless + volume de cache.
- Clone/fetch des repos dans un dossier éphémère.
- Cache de repos bare par URL, avec TTL et limite de taille.
- File d'attente et sémaphore pour les gros jobs.
- Timeouts et limites par plan.
- Observabilité : latence p50/p95, taux d'erreur, taux de cache, taille des réponses, crashes du binaire.
- Pas de stockage de code au-delà du cache temporaire ; politique de rétention claire.

### 9.3 Sécurité

Le code et les repos sont **non fiables**.

| Risque | Mitigation |
|---|---|
| Injection de commande | Jamais de shell ; argv fixe ; requête JSON sur stdin |
| Path traversal | En local, `--allow-local-paths` + allowlist ; en hébergé, pas de chemins locaux |
| Clone malveillant | Hooks désactivés, submodules off, filtres off, pas d'exécution de code |
| SSRF | Allowlist de schémas/hôtes, blocage des IP privées en hébergé |
| Repo géant | Limites de fichiers, bytes, profondeur, timeout |
| Parser C buggy | Processus séparé, limites mémoire, sandbox conteneur, pas de code exécuté |
| Fuite de cache | Cache par tenant, clés opaques, purge |
| Déni de service | Rate limit, quotas, taille max, concurrence bornée |
| Secrets dans les URLs | Credentials via env/secret manager, jamais loggés |

Le binaire ne fait **jamais** d'accès réseau. C'est l'API qui clone. Le binaire lit un repo local ou des fichiers. Ça simplifie la surface d'attaque.

### 9.4 Modèle économique (hypothèse)

- **CLI open source** gratuit, y compris usage commercial.
- **API hébergée** payante à l'usage (par requête ou par minute de CPU), avec un tier gratuit.
- **Équipe/CI** : dashboard, historique, quotas, SSO.
- **Pas de paywall sur le moteur local** : c'est ce qui crée l'adoption et la confiance.

Ce n'est pas le cœur du plan, mais ça oriente les choix : le binaire doit être excellent et gratuit ; l'API vend le confort, le cache, l'échelle et l'intégration.

---

## 10. Roadmap

Hypothèse : un ingénieur senior à plein temps, ou deux à mi-temps. Les durées sont des ordres de grandeur.

| Phase | Durée | Livrables | Critère de sortie |
|---|---|---|---|
| **0. Cadrage** | 3-5 jours | Schéma JSON v0, fixtures, harness de benchmark, décision de nom | Le contrat est relu ; 10 fixtures prêtes |
| **1. Tranche verticale TS** | 2 semaines | Parse TS, extraction, exact/rename/modify, CLI JSON, API `rpc`, démo statique | Le fixture de refactor fonctionne de bout en bout |
| **2. Multi-langage + moves** | 2 semaines | Python, Go, moves, fuzzy matching, confiance, golden tests | Precision ≥ 0.90 sur le synthetic dev |
| **3. Git** | 1,5 semaine | `--repo`, `--from`, `--to`, worktree, merge-base, fast mode, cache | Une PR réelle est comparée sans checkout |
| **4. Benchmark** | 1,5 semaine | 100 PRs, 300 synthetic, rapport, tuning | p50/p95 et precision/recall publiés |
| **5. API durcie** | 1 semaine | Auth, quotas, limites, OpenAPI, Docker, observabilité | Une API locale et une API conteneurisées passent les tests de charge |
| **6. UI + distribution** | 1,5 semaine | Demo live, docs, npm, GitHub Action, MCP | Un utilisateur externe peut installer et obtenir le résultat en < 5 min |

**Total** : environ 9,5 à 10 semaines de travail effectif pour un ingénieur, environ 6 semaines pour deux. Prévoir 20 % de marge, soit ~12 semaines calendaires pour un ingénieur. Une version en 8 semaines n'est réaliste qu'en coupant le MCP, la GitHub Action et un langage.

**MVP utilisable** : fin de phase 3 (CLI git + 3 langages + tranche verticale), soit ~6 semaines.  
**MVP démontrable** : fin de phase 4 (benchmark + demo), soit ~7,5 semaines.  
**MVP distribuable** : fin de phase 6, soit ~10 semaines.

**Chemin critique** : la qualité du matching et le benchmark, pas les adaptateurs de langage. Les adaptateurs sont mécaniques ; le matching est là où se joue la promesse.

**Ce qu'on ne fait pas en parallèle** : l'UI avant que le JSON soit stable. Une belle UI sur des données fausses est un piège.

---

## 11. Risques

### 11.1 Risque de nom

« SemanticDiff », « sdiff » et « cdiff » sont déjà utilisés par des outils existants. Le nom de travail retenu est **`cdiff`**. Un projet de recherche DiFS (diffusion-based failure sampling) existe, mais aucun outil de diff sémantique homonyme n'a été identifié. Avant tout branding :

- vérifier la disponibilité du nom, du domaine et des packages ;
- vérifier les trademarks ;
- choisir un nom de travail interne si nécessaire (`structdiff`, `sem-diff`, `diffscope`…).

Le nom de travail retenu est désormais `cdiff` ; « SemanticDiff » reste le nom du produit concurrent, à ne pas réutiliser.

### 11.2 Risques produit et technique

| Risque | Impact | Mitigation |
|---|---|---|
| « Sémantique » surpromis | Perte de confiance | Définition stricte, `confidence`, `evidence`, warnings |
| Faux positifs de rename/move | Le reviewer ne fait plus confiance | Seuils conservateurs, preuves, `ambiguous`, tests no-op |
| Concurrents proches | Différenciation insuffisante | API/agent-native, git ranges, benchmark, local-first |
| Repo géant lent | Promesse de latence cassée | Fast mode, cache, limites, deep mode optionnel |
| tree-sitter bug / parse error | Résultat faux ou incomplet | `parse_quality`, warnings, invariant de couverture, fuzzing |
| Matching cross-file incomplet | Moves ratés | Fast mode couvre les endpoints ; deep mode pour les références |
| Résolution de références approximative | Rename propagation incomplète | Scoping, deep mode, `confidence`, warnings ; LSP/SCIP plus tard |
| Git edge cases | Échec sur des repos réels | git système, tests d'intégration (shallow, worktree, SHA-256) |
| Schéma instable | Clients cassés | `schema_version`, tests de contrat, additive changes |
| Benchmark trop coûteux | Pas de preuve | Synthetic oracle + 30 gold + 70 non labellisés |
| API abuse | Coût/DoS | Limites, quotas, sandbox, timeout |
| Équipe aspirée par l'UI | Retard sur le cœur | UI après le JSON stable |
| Tentation LLM | Non-déterminisme, coût | Cœur déterministe ; LLM optionnel en couche séparée |

### 11.3 Risque de calendrier

Le projet peut déraper sur deux choses :

1. **La vérité terrain** : labelliser 100 PRs est long. On réduit à 30 gold + synthetic.
2. **Les cas tordus des langages** : TS overloads, Python decorators, Go generics. On les traite un par un, avec des fixtures, pas en espérant que « ça marche ».

Si le temps manque, on coupe dans cet ordre :

- deep mode ;
- MCP ;
- GitHub Action ;
- support Windows ;
- langages supplémentaires.

On ne coupe **jamais** :

- la confiance/evidence ;
- les tests no-op ;
- le benchmark ;
- la sécurité de l'API.

---

## 12. Décisions ouvertes

À trancher avant la phase 1 :

1. **Nom** : `cdiff` (nom de travail retenu, à sécuriser juridiquement ; voir §11.1).
2. **Local-first ou hosted-first ?** Recommandation : local-first, API ensuite. Le moteur local est le produit ; l'API est un accélérateur.
3. **Rust ou Go ?** Recommandation : Rust. Si l'équipe est Go, Go + cgo est viable, mais le budget perf/ mémoire est plus serré.
4. **API en Rust ou TypeScript ?** Recommandation : Rust `axum` pour rester dans un seul toolchain et un seul binaire ; TypeScript si l'équipe API est TS et que l'UI est prioritaire.
5. **Granularité par défaut** : renommages locaux ignorés (recommandé) ou exposés ?
6. **Deep mode par défaut** : non (fast), avec `--mode deep` explicite.
7. **Langages après le MVP** : Java, C#, Rust, Ruby, PHP ? À décider selon les utilisateurs, pas selon la facilité.
8. **Pricing** : à valider après les premiers utilisateurs ; ne pas bloquer le design.

---

## 13. Prochaines étapes concrètes

### Dans les 3 prochains jours

1. **Figer le schéma v0** : relire `docs/schema/`, valider les exemples, geler les noms de champs.
2. **Construire 10 fixtures** : formatage, rename local, rename de fonction, move, move+rename, signature, docs, imports, classe, parse error.
3. **Faire un spike TS** : parser les 10 fixtures, extraire les symboles, calculer les hashes, afficher un JSON brut.
4. **Brancher le harness de benchmark** : 10 PRs, `git diff` vs sortie sémantique, latence.
5. **Décider du nom** et du mode de distribution initial (binaire + npm).

### Critère de go/no-go après le spike

On continue si :

- le spike TS produit les changements attendus sur le fixture de refactor (rename + modify au minimum ; move arrive en phase 2) ;
- le formatage seul produit 0 changement ;
- le temps de parse d'un fichier de 1 000 LOC est < 15 ms ;
- le JSON est stable et relisible par un client naïf ;
- l'API peut exécuter le binaire et renvoyer la réponse sans transformation.

Sinon, on revoit l'approche avant d'investir dans l'UI.

---

## Annexe A — Pourquoi un binaire, et pas une lib dans l'API

Parce que :

- le binaire est testable seul, sans HTTP ;
- il est distribuable aux agents locaux ;
- il impose une frontière nette : l'API ne peut pas « tricher » en ajoutant de la logique ;
- il peut être sandboxé, limité et tué ;
- il peut évoluer sans redéployer l'API ;
- il peut être utilisé en CI, dans un IDE, dans un agent, ou derrière une API.

Le CLI, l'API HTTP et le MCP partagent `sd-engine` : aucune duplication de logique. Le mode `rpc` conserve une frontière de processus pour les intégrations qui veulent exécuter le binaire de façon isolée. Le coût d'un spawn ne concerne donc que ce mode, pas l'API HTTP ni le MCP.

## Annexe B — Glossaire

- **AST** : arbre syntaxique abstrait.
- **CST** : arbre syntaxique concret, produit par tree-sitter ; contient la ponctuation et les trivia.
- **Blob OID** : identifiant git d'un contenu de fichier.
- **Alpha-renaming** : renommage canonique des variables locales pour comparer deux corps à variable près.
- **Move** : changement de fichier ou de parent d'un symbole.
- **Rename** : changement de nom d'un symbole.
- **Reference-aware** : normalisation des références via une table `old_id → new_id`, pour éviter de compter les appelants comme modifiés.
- **Fast mode** : parse uniquement les fichiers modifiés.
- **Deep mode** : indexe tout le repo pour résoudre les références cross-file.
- **Merge-base** : ancêtre commun de deux révisions, base naturelle d'une PR.
- **No-op refactor** : refactor qui ne change pas la sémantique (formatage, rename local, réordonnancement).

## Annexe C — Références

- [tree-sitter](https://tree-sitter.github.io/tree-sitter/) — parser incremental, grammaires.
- [Difftastic](https://github.com/Wilfred/difftastic) — diff structurel ; [manuel](https://man.archlinux.org/man/difft.1.en.raw) pour la sortie JSON.
- [SemanticDiff](https://semanticdiff.com/vscode/) — extension VS Code / GitHub App language-aware.
- [RefactoringMiner](https://github.com/tsantalis/RefactoringMiner) — détection de refactorings.
- [sigil-diff](https://pypi.org/project/sigil-diff/) — fingerprinting structurel et bindings Python.
- [Git plumbing](https://git-scm.com/book/en/v2/Git-Internals-Plumbing-and-Porcelain) — `cat-file`, `ls-tree`, `diff-tree`.
- [JSON Schema](https://json-schema.org/) — contrat.
