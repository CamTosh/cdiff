//! Engine-level control-node coverage: inline, git, merge and squash.
//!
//! Condition extraction is TypeScript/JavaScript/TSX-only in this revision;
//! unsupported languages must say so in `control_coverage`, not look like
//! "no condition changed".

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use sd_core::model::Language;
use sd_core::schema::{ChangeType, DiffRequest, Options, RequestSource};
use sd_engine::Engine;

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

fn git_available() -> bool {
    Command::new("git")
        .arg("--version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, contents).unwrap();
}

static SEQ: AtomicU64 = AtomicU64::new(0);

fn repo() -> TempRepo {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "cdiff-controls-{}-{unique}-{seq}",
        std::process::id()
    ));
    fs::create_dir_all(&path).unwrap();
    assert!(Command::new("git")
        .arg("init")
        .arg("-q")
        .arg("-b")
        .arg("main")
        .arg(&path)
        .status()
        .unwrap()
        .success());
    write(
        &path.join("src/retry.ts"),
        "export function retry(amount: number) {\n  if (amount > 1) {\n    return 1;\n  } else {\n    return 0;\n  }\n}\n",
    );
    git(&path, &["add", "-A"]);
    git(&path, &["commit", "-qm", "base"]);
    TempRepo { path }
}

fn git_request(repo: &Path, from: &str, to: &str) -> DiffRequest {
    DiffRequest {
        source: RequestSource::Git {
            repo: repo.display().to_string(),
            from: Some(from.to_string()),
            to: Some(to.to_string()),
            revspec: None,
            staged: false,
            base: None,
            merge_base: false,
            paths: Vec::new(),
        },
        options: Options::default(),
    }
}

#[test]
fn inline_condition_change_is_reported_with_coverage() {
    let old = "export function retry(amount: number) {\n  if (amount > 1) {\n    return 1;\n  } else {\n    return 0;\n  }\n}\n";
    let new = "export function retry(amount: number) {\n  if (amount > 2) {\n    return 1;\n  } else {\n    return 0;\n  }\n}\n";
    let response = Engine::diff_inline(
        Language::TypeScript,
        old,
        new,
        Some("src/retry.ts"),
        None,
        &Options::default(),
    )
    .unwrap();
    assert_eq!(response.control_changes.len(), 1);
    assert_eq!(response.control_changes[0].kind, ChangeType::Modify);
    assert_eq!(response.control_coverage.nodes_old, 1);
    assert_eq!(response.control_coverage.nodes_new, 1);
    assert_eq!(response.control_coverage.files_unsupported, 0);
    assert!(response
        .control_coverage
        .supported_languages
        .iter()
        .any(|language| language == "typescript"));
}

#[test]
fn an_unsupported_language_is_explicit_in_control_coverage() {
    let old = "def retry(amount):\n    if amount > 1:\n        return 1\n    return 0\n";
    let new = "def retry(amount):\n    if amount > 2:\n        return 1\n    return 0\n";
    let response = Engine::diff_inline(
        Language::Python,
        old,
        new,
        Some("src/retry.py"),
        None,
        &Options::default(),
    )
    .unwrap();
    assert!(response.control_changes.is_empty());
    assert_eq!(response.control_coverage.nodes_old, 0);
    assert_eq!(response.control_coverage.nodes_new, 0);
    assert_eq!(response.control_coverage.files_unsupported, 1);
    assert!(!response
        .control_coverage
        .supported_languages
        .iter()
        .any(|language| language == "python"));
}

#[test]
fn a_merge_commit_reports_the_condition_change_against_its_first_parent() {
    if !git_available() {
        eprintln!("git is not available; skipping");
        return;
    }
    let repo = repo();
    let path = &repo.path;
    git(path, &["checkout", "-qb", "feature"]);
    write(
        &path.join("src/retry.ts"),
        "export function retry(amount: number) {\n  if (amount > 2) {\n    return 1;\n  } else {\n    return 0;\n  }\n}\n",
    );
    git(path, &["add", "-A"]);
    git(path, &["commit", "-qm", "feature retry condition"]);

    git(path, &["checkout", "-q", "main"]);
    write(&path.join("README.md"), "# Retry\n\nFeature merge.\n");
    git(path, &["add", "-A"]);
    git(path, &["commit", "-qm", "main readme"]);
    git(
        path,
        &["merge", "--no-ff", "-m", "merge feature", "feature"],
    );

    let response = Engine::execute(git_request(path, "HEAD^1", "HEAD")).unwrap();
    assert_eq!(
        response
            .control_changes
            .iter()
            .filter(|change| change.kind == ChangeType::Modify)
            .count(),
        1,
        "{:#?}",
        response.control_changes
    );
    assert_eq!(response.control_coverage.files_unsupported, 0);
}

#[test]
fn a_squash_style_commit_is_compared_by_tree_content() {
    if !git_available() {
        eprintln!("git is not available; skipping");
        return;
    }
    let repo = repo();
    let path = &repo.path;
    write(
        &path.join("src/retry.ts"),
        "export function retry(amount: number) {\n  if (amount > 2) {\n    return 1;\n  } else {\n    return 0;\n  }\n}\n",
    );
    git(path, &["add", "-A"]);
    git(path, &["commit", "-qm", "retry condition fix (#7)"]);
    let response = Engine::execute(git_request(path, "HEAD^1", "HEAD")).unwrap();
    assert_eq!(
        response
            .control_changes
            .iter()
            .filter(|change| change.kind == ChangeType::Modify)
            .count(),
        1
    );
}
