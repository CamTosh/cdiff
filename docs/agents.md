# cdiff for coding agents

`cdiff` is built to be called by an agent, not clicked by a human.

- **Non-interactive**: no TUI, no pager, no prompts. Results go to stdout,
  diagnostics to stderr.
- **Bounded**: `--stat` is a parse-free manifest. Semantic responses page with
  `--limit` / `--offset`, cap snippets with `--snippet-lines` / `--max-hunks`,
  and cap reference sites with `--impact-sites`. Every truncation is reported.
- **Honest**: every response accounts for parsed and unparsed changed files,
  including untracked files in a worktree comparison. A no-change result is
  always qualified by parsed/unparsed counts; read `coverage` and `detail`
  before trusting a negative.
- **Stable**: JSON is the contract, schema `1.2` is additive over `1.1`.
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

The server exposes `diff_worktree`, `diff_range`, `diff_manifest` and
`diff_files`. `diff_manifest` is the cheap first call; the others default to
TOON and accept `detail`, `impact`, `limit`, `offset`, `snippets` and
`public_only`.

### 2. Agent instructions

Put a short block in the repository's `AGENTS.md` (or the host's project
instructions) so the tool is the obvious choice before `git diff`:

```markdown
## Diffing

- Before summarizing or reviewing a change: `cdiff --stat --format toon`.
  It lists changed files without parsing.
- For the semantic view: `cdiff --format toon --limit 40`.
  Read `coverage`: `files_skipped > 0` means the negative is not complete.
- After a rename: check each change's `impact`. `status: references_found`
  means stale text remains; open the listed sites.
- After a signature change: `impact.kind: call_sites` lists the call sites to
  re-check. It is a textual scan, not a type check.
- Use `--scope <dir>` when only part of the tree matters; read
  `coverage.excluded` (the paths) and `coverage.excluded_files` (the count).
- Use `--impact indexed` when a rename may remain in comments/strings: it
  reports `code_references` and `text_references` separately.
- Use `--fail-on breaking` in CI to fail on breaking public changes.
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

# Review a PR: merge base against HEAD, changed snippets, repo-wide references
cdiff --base origin/main --format toon --impact repo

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
| `detail` | `manifest`, `summary` or `full`. A manifest did not parse anything. |
| `changes[]` | Symbol-level add/remove/rename/move/modify. |
| `changes[].hunks[]` | Changed line ranges plus capped `removed`/`added` lines. Sub-function granularity. |
| `changes[].impact` | `stale_references` or `call_sites`, with `status`, `scope`, `references`, `code_references`, `text_references` and capped `sites`. `method` is `text_scan` (default) or `index` (`--impact indexed`); indexed sites are classified `code`, `comment` or `string`. |
| `coverage` | `files_seen`, `files_parsed`, `files_skipped`, `files_degraded`, bounded `skipped[]` with reasons, the applied `scope`, `excluded_files` plus a bounded `excluded[]` path list, `manifest_only`, and the impact search scope. |
| `pagination` | Present when `changes`, `container_changes` or `file_changes` rows were paged: per-collection `total`, `returned`, `has_more`, `next_offset`. `pagination.files` counts `file_changes` rows, not every changed file; `coverage.files_seen` is the full changed-file count. |
| `stats` | Files parsed/skipped, insertions/deletions, per-phase timings. |
| `risk` | Evidence list. `unparsed_changed_files` and `path_scope_excluded_files` mean the negative is incomplete. |

Document formats have their own extractors: JSON/YAML keys and values,
Markdown sections, SQL tables/columns/indexes/statements. They are heuristic,
not full parsers; malformed JSON (including trailing non-whitespace content or
more than 128 nesting levels) is reported as `parse_degraded` and still
produces a whole-document change. JSONC comments and trailing commas are
tolerated.

## Exit codes

| Code | Meaning |
|---:|---|
| 0 | Success. |
| 1 | `--fail-on changes` or `--fail-on breaking` matched. The response is already on stdout. |
| 2 | Invalid usage or request. |
| 3 | Git or file access error, including a file above `--max-file-bytes`. |
| 4 | Internal error. |
| 5 | Unexpected output error. |

## Trust rules

1. `coverage.files_skipped > 0` or `coverage.excluded_files > 0` means the
   response is a partial view. It is never presented as complete.
2. `detail: manifest` means no semantic claim was made. Worktree manifests
   include untracked files; `--staged` does not, because untracked files are
   not in the index.
3. `impact.method: text_scan` includes comments, strings and docs; `index`
   classifies them separately. `no_references_found` is a search result, not a
   proof. Impact is attached to code-symbol changes only; container changes and
   document-format keys/sections are not reference-checked.
4. `hunks[].truncated` and `hunks_truncated` mean output was capped, not that
   the change is smaller than it is.
5. `stats.files_changed = coverage.files_seen`; `stats.files_parsed` is the
   number that actually contributed semantics.
