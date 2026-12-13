//! CLI wiring for the two pre-edit commands: `--baseline` must accept an
//! optional value, and `refs` must render without a diff.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

struct TempRepo {
    path: PathBuf,
}

impl Drop for TempRepo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn git(repo: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["-c", "user.email=test@example.com", "-c", "user.name=Test"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn cdiff(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cdiff"))
        .args(args)
        .output()
        .expect("run cdiff")
}

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, contents).unwrap();
}

static SEQ: AtomicU64 = AtomicU64::new(0);

fn setup() -> Option<TempRepo> {
    if !Command::new("git")
        .arg("--version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
    {
        eprintln!("git is not available; skipping");
        return None;
    }
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let path =
        std::env::temp_dir().join(format!("cdiff-cli-{}-{unique}-{seq}", std::process::id()));
    fs::create_dir_all(&path).unwrap();
    assert!(Command::new("git")
        .arg("init")
        .arg("-q")
        .arg(&path)
        .status()
        .unwrap()
        .success());
    write(
        &path.join("src/api.ts"),
        "export function fetchUser(id: string) {\n  return id;\n}\n",
    );
    write(
        &path.join("src/app.ts"),
        "import { fetchUser } from \"./api\";\nexport const user = fetchUser(\"1\");\n",
    );
    git(&path, &["add", "-A"]);
    git(&path, &["commit", "-qm", "base"]);
    Some(TempRepo { path })
}

#[test]
fn baseline_flag_records_a_tree_and_diffs_only_later_edits() {
    let Some(repo) = setup() else {
        return;
    };
    let repo_arg = repo.path.display().to_string();
    // A pre-existing user edit that must not be attributed to the later work.
    write(
        &repo.path.join("src/app.ts"),
        "import { fetchUser } from \"./api\";\n// pre-existing edit\nexport const user = fetchUser(\"1\");\n",
    );
    let status_before = git(&repo.path, &["status", "--porcelain=v1", "-uall"]);

    let baseline = cdiff(&["--repo", &repo_arg, "--baseline"]);
    assert!(
        baseline.status.success(),
        "{}",
        String::from_utf8_lossy(&baseline.stderr)
    );
    let tree = String::from_utf8_lossy(&baseline.stdout).trim().to_string();
    assert_eq!(tree.len(), 40, "{tree}");
    assert_eq!(git(&repo.path, &["cat-file", "-t", &tree]).trim(), "tree");
    assert_eq!(
        git(&repo.path, &["status", "--porcelain=v1", "-uall"]),
        status_before
    );

    write(
        &repo.path.join("src/api.ts"),
        "export function getUser(id: string) {\n  return id;\n}\n",
    );
    write(
        &repo.path.join("src/app.ts"),
        "import { getUser } from \"./api\";\n// pre-existing edit\nexport const user = getUser(\"1\");\n",
    );
    let diff = cdiff(&[
        "--repo",
        &repo_arg,
        "--baseline",
        &tree,
        "--format",
        "json",
        "--impact",
        "off",
    ]);
    assert!(
        diff.status.success(),
        "{}",
        String::from_utf8_lossy(&diff.stderr)
    );
    let response: serde_json::Value = serde_json::from_slice(&diff.stdout).unwrap();
    assert!(
        response["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|change| change["type"] == "rename" && change["name"] == "getUser"),
        "{response}"
    );
    assert!(response["coverage"]["files_seen"].as_u64().unwrap_or(0) >= 1);
}

#[test]
fn refs_subcommand_reports_pre_edit_sites() {
    let Some(repo) = setup() else {
        return;
    };
    let repo_arg = repo.path.display().to_string();
    let output = cdiff(&["refs", "fetchUser", "--repo", &repo_arg, "--format", "json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let response: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["symbol"], "fetchUser");
    assert_eq!(response["status"], "references_found");
    assert!(response["code_references"].as_u64().unwrap_or(0) >= 2);
    assert!(response["sites"]
        .as_array()
        .unwrap()
        .iter()
        .any(|site| { site["file"] == "src/app.ts" && site["kind"] == "code" }));
}

fn parsed(output: &Output) -> serde_json::Value {
    assert!(
        output.status.success(),
        "cdiff failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("valid JSON")
}

#[test]
fn digest_kind_generated_and_manifest_coverage_are_honest() {
    let Some(repo) = setup() else {
        return;
    };
    let repo_arg = repo.path.display().to_string();
    write(
        &repo.path.join("src/model.ts"),
        "export interface Config {\n  a: string;\n  b: string;\n  c: string;\n}\nexport function run() {\n  return 1;\n}\nexport function stop() {\n  return 2;\n}\n",
    );
    write(
        &repo.path.join("package-lock.json"),
        "{\n  \"lockfileVersion\": 3,\n  \"packages\": {\n    \"a\": \"1.0.0\"\n  }\n}\n",
    );
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-qm", "feature"]);
    write(
        &repo.path.join("src/model.ts"),
        "export interface Config {\n  a: string;\n  b: number;\n  c: string;\n  d: boolean;\n}\nexport function run() {\n  return 3;\n}\nexport function stop() {\n  return 2;\n}\n",
    );
    write(
        &repo.path.join("package-lock.json"),
        "{\n  \"lockfileVersion\": 3,\n  \"packages\": {\n    \"a\": \"1.0.1\"\n  }\n}\n",
    );
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-qm", "change"]);

    let digest = parsed(&cdiff(&[
        "--repo",
        &repo_arg,
        "HEAD~1..HEAD",
        "--detail",
        "digest",
        "--impact",
        "off",
        "--format",
        "json",
    ]));
    assert_eq!(digest["detail"], "digest");
    assert_eq!(digest["changes"].as_array().unwrap().len(), 0);
    assert!(digest.get("pagination").is_none());
    let aggregates = &digest["aggregates"];
    assert!(aggregates["changes"].as_u64().unwrap() >= 3);
    assert_eq!(
        aggregates["files_with_changes"], 1,
        "lockfile is generated and skipped"
    );
    assert_eq!(
        aggregates["files_seen"], 2,
        "both changed files were seen; one produced no semantic change"
    );
    assert_eq!(aggregates["files"], 1, "deprecated alias still matches");
    let kinds: Vec<&str> = aggregates["by_kind"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["kind"].as_str().unwrap())
        .collect();
    assert!(kinds.contains(&"field"), "{kinds:?}");
    assert!(kinds.contains(&"function"), "{kinds:?}");
    assert_eq!(digest["coverage"]["generated_files"], 1);
    assert!(digest["coverage"]["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["reason"] == "generated"));

    let by_role = parsed(&cdiff(&[
        "--repo",
        &repo_arg,
        "HEAD~1..HEAD",
        "--detail",
        "digest",
        "--impact",
        "off",
        "--group-by",
        "role",
        "--format",
        "json",
    ]));
    assert_eq!(by_role["aggregates"]["group_by"], "role");
    assert!(by_role["aggregates"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .any(|group| group["key"] == "source"));

    let no_fields = parsed(&cdiff(&[
        "--repo",
        &repo_arg,
        "HEAD~1..HEAD",
        "--detail",
        "digest",
        "--impact",
        "off",
        "--exclude-kind",
        "field",
        "--format",
        "json",
    ]));
    assert!(
        no_fields["aggregates"]["changes"].as_u64().unwrap()
            < aggregates["changes"].as_u64().unwrap()
    );

    let manifest = parsed(&cdiff(&[
        "--repo",
        &repo_arg,
        "HEAD~1..HEAD",
        "--stat",
        "--format",
        "json",
    ]));
    assert_eq!(manifest["coverage"]["files_skipped"], 0);
    assert_eq!(manifest["coverage"]["manifest_only_files"], 2);
    assert_eq!(manifest["coverage"]["skipped"].as_array().unwrap().len(), 0);
    assert_eq!(manifest["stats"]["files_skipped"], 0);

    let with_generated = parsed(&cdiff(&[
        "--repo",
        &repo_arg,
        "HEAD~1..HEAD",
        "--include-generated",
        "--impact",
        "off",
        "--format",
        "json",
    ]));
    assert!(with_generated["changes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|change| change["role"] == "generated"));

    // A generated file is deliberate, not an unparsed source file.
    let unparsed_ok = cdiff(&[
        "--repo",
        &repo_arg,
        "HEAD~1..HEAD",
        "--impact",
        "off",
        "--fail-on",
        "unparsed",
        "--format",
        "json",
    ]);
    assert!(
        unparsed_ok.status.success(),
        "generated skip is not unparsed"
    );

    write(&repo.path.join("notes.txt"), "unsupported\n");
    let unparsed = cdiff(&[
        "--repo",
        &repo_arg,
        "--impact",
        "off",
        "--fail-on",
        "unparsed",
        "--format",
        "json",
    ]);
    assert_eq!(unparsed.status.code(), Some(1));
}

#[test]
fn fail_on_stale_refs_gates_on_unupdated_references() {
    let Some(repo) = setup() else {
        return;
    };
    let repo_arg = repo.path.display().to_string();
    write(
        &repo.path.join("src/api.ts"),
        "export function getUser(id: string) {\n  return id;\n}\n",
    );
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-qm", "rename"]);
    let stale = cdiff(&[
        "--repo",
        &repo_arg,
        "HEAD~1..HEAD",
        "--impact",
        "indexed",
        "--fail-on",
        "stale-refs",
        "--format",
        "json",
    ]);
    assert_eq!(stale.status.code(), Some(1), "app.ts still calls fetchUser");

    write(
        &repo.path.join("src/app.ts"),
        "import { getUser } from \"./api\";\nexport const user = getUser(\"1\");\n",
    );
    let clean = cdiff(&[
        "--repo",
        &repo_arg,
        "--impact",
        "indexed",
        "--fail-on",
        "stale-refs",
        "--format",
        "json",
    ]);
    assert!(clean.status.success(), "no stale references remain");

    let no_impact = cdiff(&[
        "--repo",
        &repo_arg,
        "HEAD~1..HEAD",
        "--impact",
        "off",
        "--fail-on",
        "stale-refs",
        "--format",
        "json",
    ]);
    assert_eq!(no_impact.status.code(), Some(2));
}

#[test]
fn refs_container_qualifies_an_unqualified_symbol() {
    let Some(repo) = setup() else {
        return;
    };
    let repo_arg = repo.path.display().to_string();
    let output = cdiff(&[
        "refs",
        "fetchUser",
        "--repo",
        &repo_arg,
        "--container",
        "User",
        "--format",
        "json",
    ]);
    let value = parsed(&output);
    assert_eq!(value["symbol"], "User.fetchUser");
    assert_eq!(value["pattern"], "fetchUser");

    let qualified = cdiff(&[
        "refs",
        "User.fetchUser",
        "--repo",
        &repo_arg,
        "--container",
        "User",
        "--format",
        "json",
    ]);
    assert_eq!(qualified.status.code(), Some(2));
}
