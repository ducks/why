use anyhow::{Context, Result};
use clap::Parser;
use colored::*;
use std::collections::HashMap;

mod git;
mod github;
mod narrative;
mod sources;

use git::{BlameInfo, CommitInfo};
use sources::discourse::DiscourseSource;
use sources::github::GitHubSource;
use sources::SourceRegistry;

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

    /// Discourse URL (or set DISCOURSE_URL env var)
    #[arg(long, env = "DISCOURSE_URL")]
    discourse_url: Option<String>,

    /// Discourse API key (or set DISCOURSE_API_KEY env var)
    #[arg(long, env = "DISCOURSE_API_KEY")]
    discourse_api_key: Option<String>,

    /// Discourse API username (or set DISCOURSE_API_USERNAME env var)
    #[arg(long, env = "DISCOURSE_API_USERNAME")]
    discourse_api_username: Option<String>,

    /// Show raw data instead of narrative
    #[arg(long)]
    raw: bool,

    /// Maximum number of commits to trace back
    #[arg(long, default_value = "10")]
    max_commits: usize,

    /// Search all sources for related discussions
    #[arg(long)]
    search: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    // Build source registry
    let mut registry = SourceRegistry::new();

    // Register GitHub source
    let github = GitHubSource::from_git_remote(args.github_token.clone());
    registry.register(Box::new(github));

    // Register Discourse source if configured
    if let Some(url) = &args.discourse_url {
        let discourse = DiscourseSource::new(
            url.clone(),
            args.discourse_api_key.clone(),
            args.discourse_api_username.clone(),
        );
        registry.register(Box::new(discourse));
    } else if let Some(discourse) = DiscourseSource::from_env() {
        registry.register(Box::new(discourse));
    }

    // Show available sources
    let sources = registry.available_sources();
    if !sources.is_empty() {
        println!(
            "{} {}",
            "Sources:".dimmed(),
            sources.join(", ").dimmed()
        );
    }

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

    // Collect all text for reference detection
    let all_text: String = commits
        .iter()
        .map(|c| format!("{}\n{}", c.subject, c.body))
        .collect::<Vec<_>>()
        .join("\n");

    // Detect references using all sources
    let references = registry.detect_references(&all_text);

    if args.raw {
        print_raw(&blame_info, &commits, &references);
    } else {
        // Fetch context for all references
        let context_items = registry.fetch_all_references(&references).await;

        // Optionally search for more context
        let search_results = if args.search {
            // Use first commit subject as search query
            if let Some(first) = commits.first() {
                registry.search_all(&first.subject).await
            } else {
                vec![]
            }
        } else {
            vec![]
        };

        // Print the story
        print_story(&commits, &context_items, &search_results);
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

fn print_raw(
    blame_info: &[BlameInfo],
    commits: &[CommitInfo],
    references: &[sources::Reference],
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

        // Group by source
        let mut by_source: HashMap<&str, Vec<&str>> = HashMap::new();
        for r in references {
            by_source.entry(&r.source).or_default().push(&r.raw);
        }

        for (source, refs) in by_source {
            println!("  {}: {}", source.yellow(), refs.join(", "));
        }
    }
}

fn print_story(
    commits: &[CommitInfo],
    context_items: &[sources::ContextItem],
    search_results: &[sources::ContextItem],
) {
    println!("{}", "The Story".cyan().bold());
    println!("{}", "=========".cyan());
    println!();

    if commits.is_empty() {
        println!("No history found for this code.");
        return;
    }

    // Origin story
    let first = &commits[0];
    println!(
        "This code was {} by {} on {}.",
        "first introduced".green().bold(),
        first.author.yellow(),
        first.date
    );
    println!(
        "The initial commit said: \"{}\"",
        first.subject.italic()
    );

    if !first.body.is_empty() {
        let context: String = first.body.lines().take(2).collect::<Vec<_>>().join(" ");
        if !context.is_empty() {
            println!("  Context: {}", context.dimmed());
        }
    }

    println!();

    // Evolution
    if commits.len() > 1 {
        println!(
            "Since then, it has been {} {} time(s):",
            "modified".blue().bold(),
            commits.len() - 1
        );
        println!();

        for commit in commits.iter().skip(1) {
            println!(
                "  {} {} ({})",
                "\u{2022}".blue(),
                commit.subject,
                commit.date.dimmed()
            );
            println!("    by {}", commit.author.yellow());

            // Categorize
            if let Some(ct) = categorize_commit(&commit.subject) {
                println!("    Type: {}", ct.green());
            }

            println!();
        }
    }

    // External context
    if !context_items.is_empty() {
        println!("{}", "External Context".cyan().bold());
        println!("{}", "================".cyan());
        println!();

        for item in context_items {
            println!(
                "  {} {} {}: {}",
                "\u{2022}".blue(),
                item.source.green(),
                item.item_type,
                item.title
            );
            println!("    {}", item.url.dimmed());

            if let Some(body) = &item.body {
                let preview: String = body
                    .lines()
                    .take(2)
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(100)
                    .collect();
                if !preview.is_empty() {
                    println!("    {}", preview.dimmed());
                }
            }
            println!();
        }
    }

    // Search results
    if !search_results.is_empty() {
        println!("{}", "Related Discussions".cyan().bold());
        println!("{}", "===================".cyan());
        println!();

        for item in search_results {
            println!(
                "  {} [{}] {}",
                "\u{2022}".blue(),
                item.source.green(),
                item.title
            );
            println!("    {}", item.url.dimmed());
        }
        println!();
    }

    // Summary
    println!("{}", "Summary".cyan().bold());
    println!("{}", "=======".cyan());
    println!();

    let authors: std::collections::HashSet<_> = commits.iter().map(|c| &c.author).collect();
    let first_date = &commits[0].date;
    let last_date = &commits[commits.len() - 1].date;

    print!(
        "This code has been touched by {} contributor(s) ",
        authors.len().to_string().yellow()
    );
    print!(
        "over {} commit(s), ",
        commits.len().to_string().yellow()
    );

    if first_date == last_date {
        println!("all on {}.", first_date);
    } else {
        println!("from {} to {}.", first_date, last_date);
    }

    // Key contributors
    let mut author_counts: HashMap<&str, usize> = HashMap::new();
    for commit in commits {
        *author_counts.entry(&commit.author).or_default() += 1;
    }

    let mut sorted_authors: Vec<_> = author_counts.into_iter().collect();
    sorted_authors.sort_by(|a, b| b.1.cmp(&a.1));

    if sorted_authors.len() > 1 {
        println!();
        println!("Key contributors:");
        for (author, count) in sorted_authors.iter().take(3) {
            println!(
                "  {} {} ({} commit{})",
                "\u{2022}".blue(),
                author.yellow(),
                count,
                if *count > 1 { "s" } else { "" }
            );
        }
    }
}

fn categorize_commit(subject: &str) -> Option<&'static str> {
    let lower = subject.to_lowercase();

    if lower.starts_with("fix") || lower.contains("bugfix") || lower.contains("bug fix") {
        Some("Bug fix")
    } else if lower.starts_with("feat") || lower.starts_with("add") {
        Some("Feature")
    } else if lower.starts_with("refactor") || lower.contains("cleanup") || lower.contains("clean up") {
        Some("Refactor")
    } else if lower.starts_with("perf") || lower.contains("performance") || lower.contains("optimize") {
        Some("Performance")
    } else if lower.starts_with("doc") || lower.contains("readme") {
        Some("Documentation")
    } else if lower.starts_with("test") {
        Some("Testing")
    } else if lower.starts_with("chore") || lower.starts_with("bump") || lower.contains("upgrade") {
        Some("Maintenance")
    } else if lower.starts_with("revert") {
        Some("Revert")
    } else if lower.contains("security") || lower.contains("cve") || lower.contains("vulnerability") {
        Some("Security")
    } else {
        None
    }
}
