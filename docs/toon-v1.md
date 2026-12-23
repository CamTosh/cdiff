# cdiff TOON view v1

`--format toon` (alias `--format agent`) is a **compact projection** of the
semantic diff for LLM prompts. It is not the canonical contract: use
`--format json` when you need evidence, attributes, timings or lossless data.

The view is intentionally flattened so TOON can use tabular arrays. File paths
appear once in `files`; change rows refer to numeric file IDs.

## Example

```text
v: "1.5"
lang: typescript
summary: "2 changes, 0 container changes, 1 file change, 2 of 3 parsed, 8 lines, 27ms, 1 unparsed"
risk: high
risk_reasons[2]: breaking_public_change,unparsed_changed_files
counts: add=1 remove=0 rename=1 moved=0 modify=0 breaking=1 containers=0
detail: full
coverage: seen=3 parsed=2 skipped=1 degraded=0 generated=0 manifest=false manifest_files=0 excluded=0 skipped_truncated=false
files[3]{id,path}:
  1,docs.txt
  2,src/api.ts
  3,src/app.ts
changes[2]{n,type,kind,name,old_file,old_line,new_file,new_line,confidence,flags,role}:
  1,rename,fn,getUser,2,1,2,1,97,B,source
  2,add,const,extra,0,0,3,5,100,x,source
renames[1]{n,from,to}:
  1,fetchUser,getUser
hunks[2]{n,old,new,removed,added,truncated}:
  1,1-1,1-1,"-export function fetchUser(id: string) {","+export function getUser(id: string) {",false
impact[1]{n,kind,status,method,refs,code,text,scope,sites,truncated}:
  1,stale,found,index,1,0,1,"repo:HEAD","README.md:2",false
skipped[1]{path,reason}:
  docs.txt,unsupported_language
```

## Fields

| Field | Meaning |
|---|---|
| `v` | TOON view version (`1.5`) |
| `lang` | language name (`typescript`, `python`, `rust`, `cpp`, `csharp`, …) or `mixed` |
| `summary` | semantic changes, container changes, file changes, parsed/total files, changed lines, engine ms, unparsed count |
| `risk` | `low`, `medium` or `high` |
| `risk_reasons` | evidence strings behind the risk level |
| `counts` | add/remove/rename/moved/modify/breaking counts, plus `containers` |
| `commit` | short SHA when the range contains exactly one commit |
| `detail` | `manifest`, `summary`, `digest` or `full` |
| `coverage` | compact parsed/skipped/degraded/generated/manifest counters; see JSON `coverage` |
| `control_coverage` | languages that extract control nodes, old/new node counts, unsupported changed files |
| `controls` | one row per condition delta: `n,type,kind,expression,old_file,old_line,new_file,new_line,confidence,flags,scope,branch,label` |
| `aggregates` | whole-set totals before paging (`changes`, `files_seen`, `files_with_changes`, `breaking`); present for semantic detail levels |
| `agg_kind` | one row per symbol kind: `kind,changes,breaking` |
| `agg_role` | one row per role: `role,changes,breaking` |
| `agg_group` | **`aggregates.groups`** rendered: primary `--group-by` projection with `key,role,changes,breaking,kinds` |
| `page` | only when paged: returned/total for changes, containers and files, offset, limit and next-page hint |
| `files` | `id,path`; IDs are local to this response |
| `changes` | one row per semantic change; `role` is `source`, `test`, `docs`, `migration`, `config`, `generated` or empty when unknown |
| `container_changes` | only when a container changed; see below |
| `renames` | only when a symbol name changed; `n` matches `changes.n` |
| `signatures` | only when a signature changed; `n` matches `changes.n` |
| `file_changes` | file-level add/remove/rename/move/modify with `add`/`del` counts and a `role` (`source`, `test`, `docs`, `migration`, `config`, `generated`, or empty when unknown) |
| `manifest_files` | manifest responses only: one `type,path,add,del,role` table. It replaces the `files` + `file_changes` ID tables, so a manifest does not list the same paths twice. |
| `hunks` | changed-line snippets; `n` matches `changes.n`, ranges are `start-end` |
| `branches` | preprocessor branch changes; `n` matches `changes.n` |
| `dependencies` | file-level import changes: `file`, `added`, `removed` joined by `\|` |
| `impact` | reference-check result; `kind` is `stale` or `calls`, `status` is `found`, `none` or `unchecked`, `method` is `index` or `text_scan`, `refs`/`code`/`text` counts, `sites` is `file:line` joined by `\|` |
| `skipped` | bounded unparsed-file list with machine-readable reasons |
| `excluded` | bounded list of changed paths removed by `--scope` |
| `warnings` | parse/skip warnings |

### `changes`

| Column | Meaning |
|---|---|
| `n` | 1-based row number |
| `type` | `rename`, `move`, `modify`, `add`, `remove` |
| `kind` | `fn`, `meth`, `class`, `iface`, `type`, `struct`, `enum`, `const`, `var`, `mod`, `field`, `mac` |
| `name` | symbol name |
| `old_file` | file ID before, `0` if absent |
| `old_line` | start line before, `0` if absent |
| `new_file` | file ID after, `0` if absent |
| `new_line` | start line after, `0` if absent |
| `confidence` | integer percentage (0–100) |
| `flags` | compact flags below |
| `role` | `source`, `test`, `docs`, `migration`, `config` or empty |

### `container_changes`

Container-level changes are reported separately because moving a container
moves every declaration inside it; the children are not repeated as symbol
moves. `containers` are Rust `impl`/`trait` blocks (impl origin is part of the
identity), C++/C#/PHP/TypeScript namespaces and modules, Rust modules, Swift
extensions and Ruby modules.

| Column | Meaning |
|---|---|
| `n` | 1-based row number |
| `type` | `rename`, `move`, `modify`, `add`, `remove` |
| `ckind` | `impl`, `trait`, `ns`, `mod`, `ext` |
| `name` | display name; for trait impls `Display for User` |
| `old_file`, `old_line`, `new_file`, `new_line` | file IDs and start lines, `0` if absent |
| `confidence` | integer percentage (0–100) |
| `flags` | same flags as `changes` |
| `role` | `source`, `test`, `docs`, `migration`, `config` or empty |

### Flags

| Flag | Meaning |
|---|---|
| `B` | breaking |
| `P` | parse degraded |
| `?` | confidence below 80 |
| `A` | ambiguous match |
| `x` | no flag |

Flags are concatenated, e.g. `BP` means breaking + parse degraded.

## Why this is token-efficient

The full JSON contains engine metadata, evidence arrays, attributes, timings and
nested locations. The TOON view keeps only the decision surface and uses
tabular rows. On the repository fixtures the compact projection has historically
measured about 61–64% fewer `cl100k_base` tokens than JSON; the 1.4 fields
(coverage, hunks, impact, aggregates) and 1.5 control fields add detail but stay bounded by `--limit`,
`--snippet-lines` and `--impact-sites`.

## Refs view

`cdiff refs <symbol> --format toon` is a separate, single-purpose view (not a
diff, so it has no `changes`/`coverage` tables):

```text
v: "1.5"
symbol: User.fetch
pattern: fetch
method: index
scope: "repo:worktree"
status: found
references: 3
code: 2
text: 1
files_scanned: 2
files_total: 9
sites[2]{file,line,column,kind,excerpt}:
  src/api.ts,4,6,code,fetch(id);
  README.md,2,6,doc,Uses fetch.
truncated: false
note: lexical whole-repo index ...
```

`kind` is `code`, `comment`, `string` or `doc`; `sites` is capped by `--sites`
(default 20, `0` = unlimited).

Use JSON for tools that need the full contract. Use TOON when an agent needs to
know **what changed** and then decide which files to open.
