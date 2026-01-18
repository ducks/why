use anyhow::{Context, Result};
use clap::Parser;
use colored::*;
use regex::Regex;
use std::collections::HashMap;

mod git;
mod github;
mod narrative;

use git::{BlameInfo, CommitInfo};
use github::GitHubClient;
use narrative::Narrator;

#[derive(Parser, Debug)]
#[command(name = "why")]
#[command(about = "Understand why code exists - trace history, find context, tell the story")]
#[command(version)]
struct Args {
    /// File to analyze
    file: String,

    /// Specific line number to focus on
    #[arg(short, long)]
    line: Option<usize>,

    /// Line range (e.g., 10-20)
    #[arg(short, long)]
    range: Option<String>,

    /// GitHub token for API access (or set GITHUB_TOKEN env var)
    #[arg(long, env = "GITHUB_TOKEN")]
    github_token: Option<String>,

    /// Show raw data instead of narrative
    #[arg(long)]
    raw: bool,

    /// Maximum number of commits to trace back
    #[arg(long, default_value = "10")]
    max_commits: usize,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    // Determine line range to analyze
    let (start_line, end_line) = parse_line_range(&args)?;

    println!(
        "{} {}",
        "Analyzing".cyan().bold(),
        format_target(&args.file, start_line, end_line)
    );
    println!();

    // Get blame information
    let blame_info = git::blame(&args.file, start_line, end_line)
        .context("Failed to get git blame")?;

    if blame_info.is_empty() {
        println!("{}", "No git history found for this file.".yellow());
        return Ok(());
    }

    // Collect unique commits
    let unique_commits: Vec<&str> = blame_info
        .iter()
        .map(|b| b.commit.as_str())
        .collect::<std::collections::HashSet<_>>()
        .into_iter()
        .collect();

    println!(
        "{} {} unique commits touch this code",
        "Found".green(),
        unique_commits.len()
    );

    // Get detailed commit info for each
    let mut commits: Vec<CommitInfo> = Vec::new();
    for commit_hash in &unique_commits {
        if let Ok(info) = git::commit_info(commit_hash) {
            commits.push(info);
        }
    }

    // Sort by date (oldest first for narrative)
    commits.sort_by(|a, b| a.timestamp.cmp(&b.timestamp));

    // Extract issue/PR references
    let references = extract_references(&commits);

    if args.raw {
        print_raw(&blame_info, &commits, &references);
    } else {
        // Build and print narrative
        let narrator = Narrator::new();
        let github_client = args.github_token.map(|token| GitHubClient::new(token));

        let story = narrator
            .tell_story(&args.file, start_line, end_line, &commits, &references, github_client.as_ref())
            .await?;

        println!("{}", story);
    }

    Ok(())
}

fn parse_line_range(args: &Args) -> Result<(Option<usize>, Option<usize>)> {
    if let Some(line) = args.line {
        return Ok((Some(line), Some(line)));
    }

    if let Some(range) = &args.range {
        let parts: Vec<&str> = range.split('-').collect();
        if parts.len() == 2 {
            let start: usize = parts[0].parse().context("Invalid range start")?;
            let end: usize = parts[1].parse().context("Invalid range end")?;
            return Ok((Some(start), Some(end)));
        }
    }

    Ok((None, None))
}

fn format_target(file: &str, start: Option<usize>, end: Option<usize>) -> String {
    match (start, end) {
        (Some(s), Some(e)) if s == e => format!("{}:{}", file, s),
        (Some(s), Some(e)) => format!("{}:{}-{}", file, s, e),
        _ => file.to_string(),
    }
}

fn extract_references(commits: &[CommitInfo]) -> HashMap<String, Vec<String>> {
    let mut refs: HashMap<String, Vec<String>> = HashMap::new();

    // Patterns to match
    let issue_re = Regex::new(r"#(\d+)").unwrap();
    let url_re = Regex::new(r"https?://[^\s]+/(issues|pull)/(\d+)").unwrap();
    let jira_re = Regex::new(r"\b([A-Z]+-\d+)\b").unwrap();

    for commit in commits {
        let text = format!("{}\n{}", commit.subject, commit.body);

        // GitHub issues/PRs (#123)
        for cap in issue_re.captures_iter(&text) {
            refs.entry("github".to_string())
                .or_default()
                .push(format!("#{}", &cap[1]));
        }

        // Full URLs
        for cap in url_re.captures_iter(&text) {
            let ref_type = &cap[1];
            let num = &cap[2];
            refs.entry(ref_type.to_string())
                .or_default()
                .push(format!("#{}", num));
        }

        // JIRA-style
        for cap in jira_re.captures_iter(&text) {
            refs.entry("jira".to_string())
                .or_default()
                .push(cap[1].to_string());
        }
    }

    // Deduplicate
    for values in refs.values_mut() {
        values.sort();
        values.dedup();
    }

    refs
}

fn print_raw(
    blame_info: &[BlameInfo],
    commits: &[CommitInfo],
    references: &HashMap<String, Vec<String>>,
) {
    println!("{}", "=== Blame Info ===".cyan().bold());
    for blame in blame_info {
        println!(
            "  {} {} L{}: {}",
            &blame.commit[..8].yellow(),
            blame.author.green(),
            blame.line_number,
            blame.content.trim()
        );
    }

    println!();
    println!("{}", "=== Commits ===".cyan().bold());
    for commit in commits {
        println!("  {} {}", &commit.hash[..8].yellow(), commit.subject);
        println!("    {} on {}", commit.author.green(), commit.date);
        if !commit.body.is_empty() {
            for line in commit.body.lines().take(3) {
                println!("    {}", line.dimmed());
            }
        }
        println!();
    }

    if !references.is_empty() {
        println!("{}", "=== References ===".cyan().bold());
        for (ref_type, refs) in references {
            println!("  {}: {}", ref_type, refs.join(", "));
        }
    }
}
