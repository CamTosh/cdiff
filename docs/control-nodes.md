# Control nodes: runtime conditions as semantic entities

`cdiff` has always reported a changed `if` condition as a changed enclosing
function. A condition is now its own additive entity, separate from `changes`.
The entity answers *which predicate changed, in which branch, in which
enclosing declaration* without pretending that the condition is a declaration.

This layer is intentionally narrow. It currently extracts conditions only from
the TypeScript/JavaScript/TSX adapter; every other language reports no control
nodes and says so through `control_coverage`. The layer does not affect symbol
matching, field matching, containers, file changes, hunks or risk.

The supported slice was chosen from the target long-lived monorepo: roughly
10,000 tracked files, about 8,400 of them `.ts`. Starting with the TypeScript
family covers the dominant language without claiming coverage for the rest.

## Entity

```json
{
  "file": "src/retry.ts",
  "id": "ctl_5d2f627a74c6",
  "kind": "if",
  "expression": "amount > 50",
  "expression_hash": "e0083d47...",
  "enclosing": "retryBilling",
  "container": "Billing",
  "range": {"start_line": 2, "start_column": 7, "end_line": 2, "end_column": 18},
  "branch_path": ["if:then"],
  "label": null
}
```

- **kind**: `if`, `guard`, `unless`, `switch`, `switch_arm`, `loop`, `ternary`,
  `match`, `match_arm` or `catch`. `match`, `match_arm`, `unless` and `catch`
  are reserved for adapters that can represent them; TypeScript does not emit
  them.
- **expression**: predicate text without redundant outer parentheses. For a
  `switch_arm` this is the `case` value; for `default` it is `default`.
- **expression_hash**: a token hash, so reformatting the predicate does not
  count as a different condition. It is hexadecimal in the protocol.
- **enclosing / container**: nearest declaration qualified name and nearest
  structural container qualified name, resolved by source containment.
- **branch_path**: labels of enclosing branches, outermost first, for example
  `["if:then", "switch:ab12cd34ef56"]`. A nested function resets the path: a
  condition in a function defined inside an `if` is relative to that function,
  not to the outer branch.
- **label**: the node's own branch label for an arm (`case` value, `default`),
  otherwise absent.
- **id**: content-addressed inside its scope. The input includes language,
  file, enclosing declaration, container, branch path, kind, label, expression
  hash and an occurrence ordinal among identical nodes. Two identical
  conditions in different branches have different branch paths and different
  ids. Two identical conditions in the same branch get different occurrence
  ordinals.

The id is a snapshot identity, not a mutable database key. When an expression
changes, the new node has a new id; the `modify` delta links the old id to the
new id. Identity across commits is the matching policy below, not a promise
that one hash never changes.

## Supported extraction

| Language | Extract control nodes? |
|---|---|
| TypeScript / TSX / JavaScript | Yes |
| All other code and document languages | No; `control_coverage.files_unsupported` counts changed parsed files |

For TypeScript the adapter extracts:

- `if` statements (an `if` with no `else` whose then-body is a single
  `return`/`throw`/`continue`/`break` is classified as `guard`; this is a
  syntactic classification, not a semantic claim);
- `switch` discriminants and each `case`/`default` arm;
- `while`, `do` and `for` loop tests when a test expression exists;
- ternary `condition ? a : b` tests.

It does not extract `for...in`/`for...of` as predicates (there is no Boolean
test), TypeScript catch bindings (there is no catch condition), or nested
conditions inside class/interface type syntax. Conditions inside an arrow
function or nested function are still extracted; their branch path starts at
that function.

Other adapters can be added to the same layer without changing the matcher or
the transport. A new adapter must fill every field above and document its own
unparsed cases.

## Identity policy

The matcher groups nodes by **(logical file, enclosing declaration, container,
branch path, kind family)**. A file rename uses the git file-move mapping, so a
moved file does not turn every condition into a remove + add. The kind families
are `conditional` (`if`/`guard`/`unless`), `switch`, `switch_arm`, `loop`,
`ternary`, `match`, `match_arm` and `catch`.

Inside one group, old and new nodes are sorted by source position and aligned
with a deterministic cost-based sequence alignment:

- unchanged kind + label + expression hash: keep (no delta);
- in-place substitution: `modify`;
- deletion or insertion: gap.

Substitution costs more than a gap, so an unchanged condition in the middle of
an edited sequence remains anchored instead of becoming two substitutions.
Equality is exact token equality; there is no text-similarity threshold and no
fuzzy matching.

The resulting answers are:

| Situation | Result |
|---|---|
| Predicate text changes in the same scope | `modify` with old/new expression and old/new ids |
| A condition is inserted above distinct conditions | one `add`; later conditions keep their ids |
| A condition is removed | `remove` |
| A condition moves to another function/file/branch with the same expression | `move` when exactly one unmatched old and one unmatched new share kind, label and expression hash |
| A condition moves and its expression also changes | `remove` + `add` (no guess) |
| Two identical conditions exist in different branches | distinct entities; only the edited branch changes |
| A duplicate condition is inserted/removed next to an identical one | the gap is marked `attributes.ambiguous = true`, `ambiguous_reason = "duplicate_signature"` |
| Several unmatched old/new candidates could be the moved condition | remove + add, both marked `attributes.ambiguous = true`, `ambiguous_reason = "multiple_move_candidates"` |
| Unsupported language | no rows; `control_coverage.files_unsupported` counts the file |
| Degraded parse | row still emitted, `parse_degraded` evidence and confidence capped |

A moved condition is a move because its expression is unchanged and its
candidate is unique. A changed expression is never called a move, even when it
clearly moved.

A switch discriminant is part of its arms' branch label (`switch:<hash>`).
Changing the discriminant is a `modify` of the switch and moves the arms to the
new branch label rather than silently pretending the old branch label still
exists. Inserting a different switch does not affect later switches.

Merge and squash commits are ordinary tree comparisons: the matcher never reads
commit messages and therefore has no merge-specific identity rule.

## Schema

`DiffResponse` adds two additive fields:

- `control_changes`: array of `ControlChange`. Omitted when empty.
- `control_coverage`: always present:
  `{supported_languages, nodes_old, nodes_new, files_unsupported}`.

A `ControlChange` has `id`, `type` (`add`/`remove`/`modify`/`move`),
`control_kind`, `language`, `expression`, `old`/`new` `ControlLocation`,
`confidence`, optional `confidence_bucket`, `evidence` and `attributes`.
Evidence tokens are stable: `new_control`, `removed_control`, `control_modified`,
`control_moved`, `expression_changed`, `control_kind_changed`, `label_changed`,
`same_scope`, `same_expression`, `different_scope`, `different_file`,
`different_branch`, `parse_degraded`, `ambiguous_candidates`.

Condition deltas are additive. `changes`, `container_changes`,
`file_changes`, `stats.semantic_changes` and risk do not count them. A caller
that only consumes declarations sees the same response as before. A caller that
wants to know whether condition extraction ran must read `control_coverage`;
an empty `control_changes` on a Python file is not evidence that no condition
changed.

## Adversarial cases

| Case | Covered by |
|---|---|
| Two identical conditions in different branches | `identical_conditions_in_different_branches_stay_distinct` |
| Inserting a condition above | `inserting_a_condition_above_does_not_relabel_later_conditions` |
| Inserting an identical condition | `inserting_an_identical_condition_is_marked_ambiguous` |
| Move between functions | `a_condition_moved_between_functions_is_a_move` |
| Move between files | `a_condition_moved_between_files_is_a_move` |
| Move + expression change | `a_moved_and_changed_condition_is_not_guessed_as_a_move` |
| Duplicate move candidates | `duplicate_move_candidates_are_ambiguous_remove_add` |
| Removed/dead condition | `a_removed_condition_is_reported_as_a_remove` |
| Switch arms and labels | `a_switch_arm_label_change_is_an_arm_modify` |
| Loop and ternary tests | `loop_and_ternary_conditions_modify_by_expression` |
| Nested function branch reset | `conditions_inside_nested_functions_reset_the_branch_path` |
| Unsupported language | `unsupported_languages_extract_no_conditions` and `an_unsupported_language_is_explicit_in_control_coverage` |
| Merge commit | `a_merge_commit_reports_the_condition_change_against_its_first_parent` |
| Squash-style commit | `a_squash_style_commit_is_compared_by_tree_content` |

The extraction tests live in `crates/sd-lang/tests/controls.rs` and the engine
coverage tests in `crates/sd-engine/tests/controls.rs`.
