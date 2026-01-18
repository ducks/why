use anyhow::Result;
use colored::*;
use std::collections::HashMap;

use crate::git::{self, CommitInfo};
use crate::github::{GitHubClient, IssueOrPr};

pub struct Narrator;

impl Narrator {
    pub fn new() -> Self {
        Self
    }

    pub async fn tell_story(
        &self,
        _file: &str,
        _start_line: Option<usize>,
        _end_line: Option<usize>,
        commits: &[CommitInfo],
        references: &HashMap<String, Vec<String>>,
        github_client: Option<&GitHubClient>,
    ) -> Result<String> {
        let mut story = String::new();

        // Header
        story.push_str(&format!("{}\n", "The Story".cyan().bold()));
        story.push_str(&format!("{}\n\n", "=========".cyan()));

        if commits.is_empty() {
            story.push_str("No history found for this code.\n");
            return Ok(story);
        }

        // Origin story
        let first = &commits[0];
        story.push_str(&format!(
            "This code was {} by {} on {}.\n",
            "first introduced".green().bold(),
            first.author.yellow(),
            first.date
        ));

        // First commit details
        story.push_str(&format!(
            "The initial commit said: \"{}\"\n",
            first.subject.italic()
        ));

        if !first.body.is_empty() {
            let context = first.body.lines().take(2).collect::<Vec<_>>().join(" ");
            if !context.is_empty() {
                story.push_str(&format!("  Context: {}\n", context.dimmed()));
            }
        }

        story.push('\n');

        // Evolution
        if commits.len() > 1 {
            story.push_str(&format!(
                "Since then, it has been {} {} time(s):\n\n",
                "modified".blue().bold(),
                commits.len() - 1
            ));

            for commit in commits.iter().skip(1) {
                story.push_str(&format!(
                    "  {} {} ({})\n",
                    "\u{2022}".blue(),
                    commit.subject,
                    commit.date.dimmed()
                ));
                story.push_str(&format!("    by {}\n", commit.author.yellow()));

                // Try to categorize the change
                let change_type = categorize_commit(&commit.subject);
                if let Some(ct) = change_type {
                    story.push_str(&format!("    Type: {}\n", ct.green()));
                }

                story.push('\n');
            }
        }

        // GitHub context
        if let Some(client) = github_client {
            if let Some((owner, repo)) = git::get_remote_url().and_then(|url| git::parse_github_remote(&url)) {
                story.push_str(&self.fetch_github_context(client, &owner, &repo, commits, references).await);
            }
        } else if !references.is_empty() {
            story.push_str(&format!("{}\n", "Related References".cyan().bold()));
            story.push_str(&format!("{}\n\n", "==================".cyan()));
            story.push_str("(Set GITHUB_TOKEN to fetch full details)\n\n");

            for (ref_type, refs) in references {
                story.push_str(&format!("  {}: {}\n", ref_type.yellow(), refs.join(", ")));
            }
            story.push('\n');
        }

        // Summary
        story.push_str(&format!("{}\n", "Summary".cyan().bold()));
        story.push_str(&format!("{}\n\n", "=======".cyan()));

        let authors: std::collections::HashSet<_> = commits.iter().map(|c| &c.author).collect();
        let first_date = &commits[0].date;
        let last_date = &commits[commits.len() - 1].date;

        story.push_str(&format!(
            "This code has been touched by {} contributor(s) ",
            authors.len().to_string().yellow()
        ));
        story.push_str(&format!(
            "over {} commit(s), ",
            commits.len().to_string().yellow()
        ));

        if first_date == last_date {
            story.push_str(&format!("all on {}.\n", first_date));
        } else {
            story.push_str(&format!("from {} to {}.\n", first_date, last_date));
        }

        // Key contributors
        let mut author_counts: HashMap<&str, usize> = HashMap::new();
        for commit in commits {
            *author_counts.entry(&commit.author).or_default() += 1;
        }

        let mut sorted_authors: Vec<_> = author_counts.into_iter().collect();
        sorted_authors.sort_by(|a, b| b.1.cmp(&a.1));

        if sorted_authors.len() > 1 {
            story.push_str("\nKey contributors:\n");
            for (author, count) in sorted_authors.iter().take(3) {
                story.push_str(&format!(
                    "  {} {} ({} commit{})\n",
                    "\u{2022}".blue(),
                    author.yellow(),
                    count,
                    if *count > 1 { "s" } else { "" }
                ));
            }
        }

        Ok(story)
    }

    async fn fetch_github_context(
        &self,
        client: &GitHubClient,
        owner: &str,
        repo: &str,
        commits: &[CommitInfo],
        references: &HashMap<String, Vec<String>>,
    ) -> String {
        let mut context = String::new();

        // Try to find PRs for commits
        let mut found_prs: Vec<IssueOrPr> = Vec::new();

        for commit in commits.iter().take(3) {
            if let Ok(prs) = client.search_prs_for_commit(owner, repo, &commit.hash).await {
                for pr in prs {
                    found_prs.push(IssueOrPr::PullRequest(pr));
                }
            }
        }

        // Fetch referenced issues/PRs
        if let Some(github_refs) = references.get("github") {
            for reference in github_refs.iter().take(5) {
                let num: u64 = reference
                    .trim_start_matches('#')
                    .parse()
                    .unwrap_or(0);

                if num > 0 {
                    if let Ok(item) = client.get_issue_or_pr(owner, repo, num).await {
                        found_prs.push(item);
                    }
                }
            }
        }

        if !found_prs.is_empty() {
            context.push_str(&format!("{}\n", "GitHub Context".cyan().bold()));
            context.push_str(&format!("{}\n\n", "==============".cyan()));

            // Dedupe by number
            let mut seen = std::collections::HashSet::new();
            for item in found_prs {
                if seen.insert(item.number()) {
                    context.push_str(&format!(
                        "  {} {} #{}: {}\n",
                        "\u{2022}".blue(),
                        item.type_name().green(),
                        item.number(),
                        item.title()
                    ));
                    context.push_str(&format!("    {}\n", item.url().dimmed()));

                    if let Some(body) = item.body() {
                        let preview: String = body
                            .lines()
                            .take(2)
                            .collect::<Vec<_>>()
                            .join(" ")
                            .chars()
                            .take(100)
                            .collect();

                        if !preview.is_empty() {
                            context.push_str(&format!("    {}\n", preview.dimmed()));
                        }
                    }
                    context.push('\n');
                }
            }
        }

        context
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
