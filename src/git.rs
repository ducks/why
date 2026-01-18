use anyhow::{Context, Result};
use std::process::Command;

#[derive(Debug, Clone)]
pub struct BlameInfo {
    pub commit: String,
    pub author: String,
    pub line_number: usize,
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct CommitInfo {
    pub hash: String,
    pub author: String,
    pub email: String,
    pub date: String,
    pub timestamp: i64,
    pub subject: String,
    pub body: String,
}

/// Get blame information for a file, optionally filtered to a line range
pub fn blame(
    file: &str,
    start_line: Option<usize>,
    end_line: Option<usize>,
) -> Result<Vec<BlameInfo>> {
    let mut cmd = Command::new("git");
    cmd.arg("blame").arg("--porcelain");

    if let (Some(start), Some(end)) = (start_line, end_line) {
        cmd.arg(format!("-L{},{}", start, end));
    }

    cmd.arg(file);

    let output = cmd.output().context("Failed to run git blame")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("git blame failed: {}", stderr);
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_porcelain_blame(&stdout)
}

fn parse_porcelain_blame(output: &str) -> Result<Vec<BlameInfo>> {
    let mut results = Vec::new();
    let mut lines = output.lines().peekable();

    while let Some(line) = lines.next() {
        // First line of a block: <hash> <orig-line> <final-line> [<count>]
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.is_empty() || parts[0].len() < 40 {
            continue;
        }

        let commit = parts[0].to_string();
        let line_number: usize = parts.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);

        // Read header lines until we hit the content line (starts with \t)
        let mut author = String::new();

        while let Some(header_line) = lines.next() {
            if header_line.starts_with('\t') {
                // This is the content line
                results.push(BlameInfo {
                    commit: commit.clone(),
                    author: author.clone(),
                    line_number,
                    content: header_line[1..].to_string(),
                });
                break;
            }

            if header_line.starts_with("author ") {
                author = header_line[7..].to_string();
            }
        }
    }

    Ok(results)
}

/// Get detailed information about a specific commit
pub fn commit_info(hash: &str) -> Result<CommitInfo> {
    // Format: hash|author|email|timestamp|subject
    let output = Command::new("git")
        .args([
            "log",
            "-1",
            "--format=%H|%an|%ae|%at|%s",
            hash,
        ])
        .output()
        .context("Failed to run git log")?;

    if !output.status.success() {
        anyhow::bail!("git log failed for commit {}", hash);
    }

    let line = String::from_utf8_lossy(&output.stdout);
    let parts: Vec<&str> = line.trim().splitn(5, '|').collect();

    if parts.len() < 5 {
        anyhow::bail!("Unexpected git log output format");
    }

    // Get the body separately
    let body_output = Command::new("git")
        .args(["log", "-1", "--format=%b", hash])
        .output()
        .context("Failed to get commit body")?;

    let body = String::from_utf8_lossy(&body_output.stdout).trim().to_string();

    // Get formatted date
    let date_output = Command::new("git")
        .args(["log", "-1", "--format=%ci", hash])
        .output()
        .context("Failed to get commit date")?;

    let date = String::from_utf8_lossy(&date_output.stdout)
        .trim()
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_string();

    Ok(CommitInfo {
        hash: parts[0].to_string(),
        author: parts[1].to_string(),
        email: parts[2].to_string(),
        timestamp: parts[3].parse().unwrap_or(0),
        subject: parts[4].to_string(),
        date,
        body,
    })
}

/// Get the remote URL for the current repository
pub fn get_remote_url() -> Option<String> {
    let output = Command::new("git")
        .args(["remote", "get-url", "origin"])
        .output()
        .ok()?;

    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        None
    }
}

/// Parse a GitHub remote URL into owner/repo
pub fn parse_github_remote(url: &str) -> Option<(String, String)> {
    // Handle SSH format: git@github.com:owner/repo.git
    if url.starts_with("git@github.com:") {
        let path = url.trim_start_matches("git@github.com:");
        let path = path.trim_end_matches(".git");
        let parts: Vec<&str> = path.splitn(2, '/').collect();
        if parts.len() == 2 {
            return Some((parts[0].to_string(), parts[1].to_string()));
        }
    }

    // Handle HTTPS format: https://github.com/owner/repo.git
    if url.contains("github.com") {
        let path = url
            .trim_start_matches("https://github.com/")
            .trim_start_matches("http://github.com/")
            .trim_end_matches(".git");
        let parts: Vec<&str> = path.splitn(2, '/').collect();
        if parts.len() == 2 {
            return Some((parts[0].to_string(), parts[1].to_string()));
        }
    }

    None
}

/// Get commits that modified a specific file
pub fn file_history(file: &str, max_commits: usize) -> Result<Vec<String>> {
    let output = Command::new("git")
        .args([
            "log",
            "--format=%H",
            &format!("-{}", max_commits),
            "--follow",
            "--",
            file,
        ])
        .output()
        .context("Failed to get file history")?;

    if !output.status.success() {
        anyhow::bail!("git log failed for file {}", file);
    }

    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|s| s.to_string())
        .collect())
}
