use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use anyhow::{anyhow, bail, Context, Result};
use sd_core::schema::{FileChange, FileChangeType};

#[derive(Clone, Debug)]
pub struct GitFilePair {
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub old_source: Option<String>,
    pub new_source: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct GitDiff {
    pub pairs: Vec<GitFilePair>,
    pub file_changes: Vec<FileChange>,
    pub file_moves: Vec<(String, String)>,
    pub warnings: Vec<String>,
    pub commit: Option<String>,
}

pub struct GitRepo {
    path: PathBuf,
}

impl GitRepo {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Ok(Self {
            path: path.as_ref().to_path_buf(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn diff(
        &self,
        from: &str,
        to: &str,
        merge_base: bool,
        paths: &[String],
    ) -> Result<GitDiff> {
        let worktree = to.eq_ignore_ascii_case("WORKTREE");
        let index = to.eq_ignore_ascii_case("INDEX");
        let merged_range;
        let merge_base_ref;
        let commit_range;
        let mut args = vec![
            "diff",
            "--raw",
            "-z",
            "--no-abbrev",
            "-M",
            "--diff-filter=ACMRDT",
        ];
        if merge_base {
            if worktree || index {
                merge_base_ref = Some(self.merge_base(from, "HEAD")?);
                merged_range = None;
                commit_range = None;
            } else {
                let base = self.merge_base(from, to)?;
                merge_base_ref = None;
                merged_range = Some(format!("{base}..{to}"));
                commit_range = Some(format!("{base}..{to}"));
            }
        } else {
            merge_base_ref = None;
            merged_range = None;
            commit_range = if worktree || index {
                None
            } else {
                Some(format!("{from}..{to}"))
            };
        }

        if index {
            args.push("--cached");
            args.push(merge_base_ref.as_deref().unwrap_or(from));
        } else if merge_base {
            if let Some(base) = &merge_base_ref {
                args.push(base);
            } else if let Some(range) = &merged_range {
                args.push(range);
            }
        } else {
            args.push(from);
            if !worktree {
                args.push(to);
            }
        }
        if !paths.is_empty() {
            args.push("--");
            for path in paths {
                args.push(path);
            }
        }

        // Start the content and commit-log processes before waiting on the
        // diff process so their startup costs overlap.
        let mut cat = CatFile::new(&self.path)?;
        let log_child = commit_range
            .as_deref()
            .map(|range| self.spawn_git(&["log", "--format=%H", "--max-count=2", range]))
            .transpose()?;
        let output = match self.git(&args) {
            Ok(output) => output,
            Err(error) => {
                if let Some(mut child) = log_child {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                return Err(error);
            }
        };
        let entries = parse_raw_diff(&output.stdout)?;
        let has_entries = !entries.is_empty();

        let mut diff = GitDiff::default();
        for entry in entries {
            let old_path = entry.old_path.clone();
            let new_path = entry.new_path.clone();

            let old_source = if !is_zero_oid(&entry.old_oid) {
                let bytes = cat.read_blob(&entry.old_oid)?;
                String::from_utf8(bytes).ok()
            } else {
                None
            };
            let new_source = if worktree {
                new_path
                    .as_deref()
                    .map(|path| read_worktree(&self.path, path))
                    .transpose()?
                    .flatten()
            } else if !is_zero_oid(&entry.new_oid) {
                let bytes = cat.read_blob(&entry.new_oid)?;
                String::from_utf8(bytes).ok()
            } else {
                None
            };

            if old_path.is_some() && old_source.is_none() {
                diff.warnings.push(format!(
                    "old side of {} is not valid UTF-8 or missing",
                    old_path.as_deref().unwrap_or("?")
                ));
            }
            if new_path.is_some() && new_source.is_none() {
                diff.warnings.push(format!(
                    "new side of {} is not valid UTF-8 or missing",
                    new_path.as_deref().unwrap_or("?")
                ));
            }

            if let Some(change) = entry.file_change() {
                if let FileChangeType::Rename | FileChangeType::Move = change.kind {
                    if let (Some(old), Some(new)) = (&old_path, &new_path) {
                        diff.file_moves.push((old.clone(), new.clone()));
                    }
                }
                diff.file_changes.push(change);
            }

            diff.pairs.push(GitFilePair {
                old_path,
                new_path,
                old_source,
                new_source,
            });
        }

        if has_entries {
            diff.commit = match log_child {
                Some(child) => parse_commit_log(child)?,
                None => None,
            };
        }

        Ok(diff)
    }

    fn merge_base(&self, from: &str, to: &str) -> Result<String> {
        let output = self.git(&["merge-base", from, to])?;
        let base = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if base.is_empty() {
            bail!("no merge base between {from} and {to}");
        }
        Ok(base)
    }

    fn spawn_git(&self, args: &[&str]) -> Result<Child> {
        Command::new("git")
            .arg("-C")
            .arg(&self.path)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("failed to run git {}", args.join(" ")))
    }

    fn git(&self, args: &[&str]) -> Result<std::process::Output> {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.path)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .output()
            .with_context(|| format!("failed to run git {}", args.join(" ")))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let first_line = stderr
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("unknown git error");
            bail!("{first_line}");
        }
        Ok(output)
    }
}

#[derive(Clone, Debug)]
struct GitEntry {
    status: char,
    old_path: Option<String>,
    new_path: Option<String>,
    old_oid: String,
    new_oid: String,
}

impl GitEntry {
    fn file_change(&self) -> Option<FileChange> {
        let (kind, old_path, new_path) = match self.status {
            'A' => (FileChangeType::Add, None, self.new_path.clone()),
            'D' => (FileChangeType::Remove, self.old_path.clone(), None),
            'R' => (
                if same_parent(self.old_path.as_deref(), self.new_path.as_deref()) {
                    FileChangeType::Rename
                } else {
                    FileChangeType::Move
                },
                self.old_path.clone(),
                self.new_path.clone(),
            ),
            'C' => (FileChangeType::Add, None, self.new_path.clone()),
            _ => return None,
        };
        Some(FileChange {
            kind,
            old_path,
            new_path,
            confidence: 1.0,
            attributes: BTreeMap::new(),
        })
    }
}

fn parse_raw_diff(bytes: &[u8]) -> Result<Vec<GitEntry>> {
    let tokens: Vec<&[u8]> = bytes
        .split(|byte| *byte == 0)
        .filter(|token| !token.is_empty())
        .collect();
    let mut entries = Vec::new();
    let mut idx = 0;
    while idx < tokens.len() {
        let meta = String::from_utf8_lossy(tokens[idx]);
        idx += 1;
        if !meta.starts_with(':') {
            bail!("malformed git raw diff metadata: {meta:?}");
        }
        let parts: Vec<&str> = meta[1..].split(' ').collect();
        if parts.len() < 5 {
            bail!("malformed git raw diff metadata: {meta:?}");
        }
        let old_oid = parts[2].to_string();
        let new_oid = parts[3].to_string();
        let Some(status) = parts[4].chars().next() else {
            continue;
        };

        if matches!(status, 'R' | 'C') {
            if idx + 1 >= tokens.len() {
                bail!("malformed git rename/copy record");
            }
            let old_path = String::from_utf8_lossy(tokens[idx]).to_string();
            let new_path = String::from_utf8_lossy(tokens[idx + 1]).to_string();
            idx += 2;
            entries.push(GitEntry {
                status,
                old_path: Some(old_path),
                new_path: Some(new_path),
                old_oid,
                new_oid,
            });
        } else {
            if idx >= tokens.len() {
                bail!("malformed git status record");
            }
            let path = String::from_utf8_lossy(tokens[idx]).to_string();
            idx += 1;
            let old_path = if status == 'A' {
                None
            } else {
                Some(path.clone())
            };
            let new_path = if status == 'D' { None } else { Some(path) };
            entries.push(GitEntry {
                status,
                old_path,
                new_path,
                old_oid,
                new_oid,
            });
        }
    }
    Ok(entries)
}

fn is_zero_oid(oid: &str) -> bool {
    oid.chars().all(|c| c == '0')
}

fn same_parent(old: Option<&str>, new: Option<&str>) -> bool {
    match (old, new) {
        (Some(old), Some(new)) => Path::new(old).parent() == Path::new(new).parent(),
        _ => false,
    }
}

fn read_worktree(repo: &Path, path: &str) -> Result<Option<String>> {
    let full = repo.join(path);
    if !full.is_file() {
        return Ok(None);
    }
    let bytes = fs::read(&full)
        .with_context(|| format!("failed to read worktree file {}", full.display()))?;
    Ok(String::from_utf8(bytes).ok())
}

fn parse_commit_log(child: Child) -> Result<Option<String>> {
    let output = child
        .wait_with_output()
        .context("failed to read git log output")?;
    if !output.status.success() {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines().filter(|line| !line.is_empty());
    let first = lines.next();
    let second = lines.next();
    if second.is_some() {
        return Ok(None);
    }
    Ok(first.map(|sha| sha.trim().to_string()))
}

struct CatFile {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl CatFile {
    fn new(repo: &Path) -> Result<Self> {
        let mut child = Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(["cat-file", "--batch"])
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("failed to start git cat-file --batch")?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("git cat-file stdin unavailable"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("git cat-file stdout unavailable"))?;
        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        })
    }

    fn read_blob(&mut self, oid: &str) -> Result<Vec<u8>> {
        writeln!(self.stdin, "{oid}")?;
        self.stdin.flush()?;

        let mut header = String::new();
        self.stdout
            .read_line(&mut header)
            .context("failed to read cat-file header")?;
        let parts: Vec<&str> = header.trim_end().split(' ').collect();
        if parts.len() < 3 || parts[1] == "missing" {
            bail!("git object {oid} is missing");
        }
        let size: usize = parts[2]
            .parse()
            .with_context(|| format!("bad cat-file size in {header:?}"))?;
        let mut data = vec![0u8; size];
        self.stdout
            .read_exact(&mut data)
            .context("failed to read git blob")?;
        let mut newline = [0u8; 1];
        self.stdout
            .read_exact(&mut newline)
            .context("failed to consume cat-file newline")?;
        Ok(data)
    }
}

impl Drop for CatFile {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
