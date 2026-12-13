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
