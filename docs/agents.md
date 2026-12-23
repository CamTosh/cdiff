# cdiff for coding agents

`cdiff` is built to be called by an agent, not clicked by a human.

- **Non-interactive**: no TUI, no pager, no prompts. Results go to stdout,
  diagnostics to stderr.
- **Bounded**: `--stat` is a parse-free manifest. Semantic responses page with
  `--limit` / `--offset`, cap snippets with `--snippet-lines` / `--max-hunks`,
  and cap reference sites with `--impact-sites`. Every truncation is reported.
  The default reference check is `--impact indexed` (whole tree, code vs
  comment/string/doc) for every output format and every surface; `--format`
  never changes reference semantics. Use `--impact repo` only when a plain
  textual scan is enough.
- **Honest**: every response accounts for parsed and unparsed changed files,
  including untracked files in a worktree comparison. A no-change result is
  always qualified by parsed/unparsed counts; read `coverage` and `detail`
  before trusting a negative.
- **Stable**: JSON is the contract, schema `1.5` is additive over `1.4`.
  TOON is the token-efficient projection of the same data.
- **Fast**: one process, no daemon, no state, no Rust at runtime.

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/CamTosh/cdiff/main/scripts/install.sh | sh
```

This installs `cdiff` into `~/.local/bin`. Add `cdiff-mcp` (the MCP server) or
`cdiff-api` if you need them:

```bash
curl -fsSL https://raw.githubusercontent.com/CamTosh/cdiff/main/scripts/install.sh \
  | sh -s -- --bin all
```

If no prebuilt asset exists for the platform, the script prints the cargo
fallback:

```bash
cargo install cdiff cdiff-mcp cdiff-api
```

## Wire it into the environment (do this once per environment)

Tools are not remembered between sessions. Make cdiff discoverable without a
prompt:

### 1. MCP server

Add this to the MCP configuration used by the host (Claude Code, Cursor, or any
MCP client):

```json
{
  "mcpServers": {
    "cdiff": {
      "command": "cdiff-mcp",
      "args": []
    }
  }
}
```

A copy is in [`examples/mcp-config.json`](../examples/mcp-config.json).

The server exposes `diff_worktree`, `diff_range`, `diff_manifest`, `diff_files`
and `references`. `diff_manifest` is the cheap first call; `references` answers
"who uses this symbol?" before editing. The diff tools default to TOON and
accept `detail`, `impact`, `limit`, `offset`, `snippets`, `public_only`, `kind`,
`exclude_kind`, `include_generated` and `group_by`; `references` accepts
`symbol`, `container`, `repo`, `sites` and `format`. Its JSON payload is
[refs-v1.schema.json](schema/refs-v1.schema.json); it is not a `DiffResponse`.

### 2. Agent instructions

Put a short block in the repository's `AGENTS.md` (or the host's project
instructions) so the tool is the obvious choice before `git diff`:

```markdown
## Diffing

- Before editing a symbol: `cdiff refs <symbol> --format toon`. Sites are
  classified `code`, `comment`, `string` or `doc`; it is a name scan, not a
  type-checked call graph. If you know the container, `cdiff refs <member>
  --container <Type>` qualifies it (`--container Store` = `Store.member`) and
  avoids whole-tree noise for generic names.
- Before editing in a dirty worktree: `BASE=$(cdiff --baseline)`. It writes a
  tree object without touching refs or the index; later `cdiff --baseline
  "$BASE"` shows only your edits, untracked files included.
- Before summarizing or reviewing a change: `cdiff --stat --format toon`.
  It lists changed files without parsing.
- For the semantic view: `cdiff --format toon --limit 40`.
  Read `coverage`: `files_skipped > 0` means the negative is not complete.
  Generated files are skipped by default and listed with `reason: "generated"`;
  pass `--include-generated` only when their content matters.
- On a large commit, start with `cdiff --detail digest --exclude-kind field`
  (add `--format toon`): it returns whole-set `aggregates` by file, role and
  kind with no change rows. Then page only the files or kinds that matter with
  `--kind`, `--exclude-kind` or `-- <path>`.
- After a rename: check each change's `impact`. `status: references_found`
  means stale text remains; open the listed sites. Impact is indexed by
  default; `method: "text_scan"` means you asked for `--impact repo`.
- After a signature change: `impact.kind: call_sites` lists the call sites to
  re-check. It is a lexical scan, not a type check.
- Use `--scope <dir>` when only part of the tree matters; read
  `coverage.excluded` (the paths) and `coverage.excluded_files` (the count).
- Reference sites are classified `code`, `comment`, `string` and `doc`; read
  `code_references` and `text_references` separately.
- Member references are qualified. For `Store.cookie`, the scan counts
  `Store.cookie`, member access (`.cookie`, `?.cookie`, `Type::cookie`,
  `->cookie`) and bare mentions in the declaring file; same-named locals in
  other files do not count. For `refs`, bare names count in files that mention
  the container. Top-level names still use the whole-tree scan.
- Use `--fail-on breaking` in CI to fail on breaking public changes;
  `--fail-on unparsed` also fails on unparsed or degraded source.
  `--fail-on stale-refs` is conservative: it fails only for an unambiguous
  **rename** whose old name still has references. Removals, moves and ambiguous
  matches are reported but do not gate; residual `.name` matches can be
  unrelated members, so review `sites` before treating it as proof.
```

### 3. Alias (optional)

```bash
git config --global alias.cdiff '!cdiff'
```

## Recipes

```bash
# Cheap manifest for a large change (no parsing)
cdiff --stat --format toon

# Semantic changes, bounded for a prompt
cdiff --format toon --limit 40

# Review a PR: merge base against HEAD, changed snippets, indexed references
cdiff --base origin/main --format toon

# Before editing: who uses this symbol?
cdiff refs getUser --format toon
cdiff refs cookie --container Store --format toon

# In a dirty worktree: record a baseline, then diff only your edits
BASE=$(cdiff --baseline)
cdiff --baseline "$BASE" --format toon

# I renamed a symbol: did I update every call site?
cdiff --format json | jq '.changes[] | {name, impact}'

# Only one folder; report what was excluded
cdiff --scope src/ --format toon

# CI: fail on a breaking public change
cdiff --base origin/main --format json --fail-on breaking

# A docs or migration change is not "nothing"
cdiff --format toon -- README.md migrations/001.sql
# dbmate up/down sections are distinguished; Prisma constraints are classified.

# A big function with several edits: one change, several hunks
cdiff --old before.ts --new after.ts --language typescript
```

## What a response contains

| Field | Meaning |
|---|---|
| `detail` | `manifest`, `summary`, `digest` or `full`. A manifest did not parse anything; a digest returns only `aggregates`. |
| `changes[]` | Symbol-level add/remove/rename/move/modify. |
| `changes[].hunks[]` | Changed line ranges plus capped `removed`/`added` lines. Sub-function granularity. |
| `changes[].impact` | `stale_references` or `call_sites`, with `status`, `scope`, `references`, `code_references`, `text_references` and capped `sites`. `method` is `index` (default) or `text_scan` (`--impact repo`); indexed sites are classified `code`, `comment`, `string` or `doc`. |
| `changes[].role`, `file_changes[].role` | `source`, `test`, `docs`, `migration`, `config` or `generated` (path heuristic), so a docs-only or migration-only change is explicit. |
| `coverage` | `files_seen`, `files_parsed`, `files_skipped`, `files_degraded`, `generated_files`, bounded `skipped[]` with reasons, the applied `scope`, `excluded_files` plus a bounded `excluded[]` path list, `manifest_only`, `manifest_only_files`, and the impact search scope. |
| `aggregates` | Whole-set totals computed before paging: `changes`, `files_seen`, `files_with_changes`, `breaking`, `by_role`, `by_kind` and `groups`. `files_seen` is every changed file; `files_with_changes` is the post-filter count; `files` is a deprecated alias for it. The primary projection is **`aggregates.groups`** (selected by `--group-by file\|role\|kind`, with per-group kind counts) — there is no top-level `groups`. |
| `pagination` | Present when `changes`, `container_changes` or `file_changes` rows were paged: per-collection `total`, `returned`, `has_more`, `next_offset`. `pagination.files` counts `file_changes` rows, not every changed file; `coverage.files_seen` is the full changed-file count. |
| `stats` | Files parsed/skipped, insertions/deletions, per-phase timings. |
| `risk` | Evidence list. `unparsed_changed_files` and `path_scope_excluded_files` mean the negative is incomplete. |

Document formats have their own extractors: JSON/YAML/TOML keys and values,
Markdown sections, SQL tables/columns/indexes/statements, Prisma
models/fields/enums. They are heuristic,
not full parsers; malformed JSON (including trailing non-whitespace content or
more than 128 nesting levels) is reported as `parse_degraded` and still
produces a whole-document change. JSONC comments and trailing commas are
tolerated; TOML supports tables, array tables, dotted/quoted keys and
multi-line values.

## Exit codes

| Code | Meaning |
|---:|---|
| 0 | Success. |
| 1 | `--fail-on changes\|breaking\|unparsed\|stale-refs` matched. The response is already on stdout. |
| 2 | Invalid usage or request. |
| 3 | Git or file access error, including a file above `--max-file-bytes`. |
| 4 | Internal error. |
| 5 | Unexpected output error. |

## Trust rules

1. `coverage.files_skipped > 0` or `coverage.excluded_files > 0` means the
   response is a partial view. `generated_files` is the deliberate subset of
   skipped files (lockfiles/build output); `files_skipped - generated_files`
   is the unparsed remainder. It is never presented as complete.
2. `detail: manifest` means no semantic claim was made. Worktree manifests
   include untracked files; `--staged` does not, because untracked files are
   not in the index.
3. `impact.method: index` (the default) classifies sites as `code`, `comment`,
   `string` or `doc`; `text_scan` includes all of them. `no_references_found`
   is a search result, not a proof. Impact is attached to code-symbol changes
   only; container changes and document-format keys/sections are not
   reference-checked, though docs can appear as `doc` text sites.
   `cdiff refs <symbol>` uses the same index.
4. `cdiff --baseline` writes a tree object only: no ref, no index update, no
   checkout. `--baseline <tree>` diffs tree-to-tree so untracked files are
   included; `git stash create` is a tracked-only manual alternative.
5. `hunks[].truncated` and `hunks_truncated` mean output was capped, not that
   the change is smaller than it is.
6. `stats.files_changed = coverage.files_seen`; `stats.files_parsed` is the
   number that actually contributed semantics. A manifest has
   `coverage.files_skipped = 0`, `coverage.manifest_only_files = files_seen` and
   no `skipped[]` table: nothing was skipped, nothing was parsed.
7. `--detail digest` makes no per-change claims beyond `aggregates`; it is a
   projection of a full match, not a manifest. `--kind`/`--exclude-kind`
   filter that match before aggregation and paging.
