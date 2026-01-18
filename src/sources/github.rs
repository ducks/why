use anyhow::{Context, Result};
use async_trait::async_trait;
use regex::Regex;
use serde::Deserialize;

use super::{ContextItem, ContextSource, Reference};

pub struct GitHubSource {
    token: Option<String>,
    owner: Option<String>,
    repo: Option<String>,
    client: reqwest::Client,
}

#[derive(Debug, Deserialize)]
struct Issue {
    number: u64,
    title: String,
    body: Option<String>,
    html_url: String,
    user: User,
    created_at: String,
}

#[derive(Debug, Deserialize)]
struct PullRequest {
    number: u64,
    title: String,
    body: Option<String>,
    html_url: String,
    user: User,
    created_at: String,
}

#[derive(Debug, Deserialize)]
struct User {
    login: String,
}

impl GitHubSource {
    pub fn new(token: Option<String>, owner: Option<String>, repo: Option<String>) -> Self {
        Self {
            token,
            owner,
            repo,
            client: reqwest::Client::new(),
        }
    }

    /// Try to detect owner/repo from git remote
    pub fn from_git_remote(token: Option<String>) -> Self {
        let (owner, repo) = crate::git::get_remote_url()
            .and_then(|url| crate::git::parse_github_remote(&url))
            .map(|(o, r)| (Some(o), Some(r)))
            .unwrap_or((None, None));

        Self::new(token, owner, repo)
    }

    async fn fetch_issue(&self, number: u64) -> Result<Issue> {
        let (owner, repo) = self.owner_repo()?;
        let url = format!(
            "https://api.github.com/repos/{}/{}/issues/{}",
            owner, repo, number
        );

        let mut req = self.client
            .get(&url)
            .header("User-Agent", "why-cli")
            .header("Accept", "application/vnd.github+json");

        if let Some(token) = &self.token {
            req = req.header("Authorization", format!("Bearer {}", token));
        }

        let response = req.send().await.context("Failed to fetch issue")?;

        if !response.status().is_success() {
            anyhow::bail!("GitHub API error: {}", response.status());
        }

        response.json().await.context("Failed to parse issue")
    }

    async fn fetch_pr(&self, number: u64) -> Result<PullRequest> {
        let (owner, repo) = self.owner_repo()?;
        let url = format!(
            "https://api.github.com/repos/{}/{}/pulls/{}",
            owner, repo, number
        );

        let mut req = self.client
            .get(&url)
            .header("User-Agent", "why-cli")
            .header("Accept", "application/vnd.github+json");

        if let Some(token) = &self.token {
            req = req.header("Authorization", format!("Bearer {}", token));
        }

        let response = req.send().await.context("Failed to fetch PR")?;

        if !response.status().is_success() {
            anyhow::bail!("GitHub API error: {}", response.status());
        }

        response.json().await.context("Failed to parse PR")
    }

    fn owner_repo(&self) -> Result<(&str, &str)> {
        match (&self.owner, &self.repo) {
            (Some(o), Some(r)) => Ok((o.as_str(), r.as_str())),
            _ => anyhow::bail!("GitHub owner/repo not configured"),
        }
    }
}

#[async_trait]
impl ContextSource for GitHubSource {
    fn name(&self) -> &str {
        "github"
    }

    fn detect_references(&self, text: &str) -> Vec<Reference> {
        let mut refs = Vec::new();

        // Match #123 style references
        let issue_re = Regex::new(r"#(\d+)").unwrap();
        for cap in issue_re.captures_iter(text) {
            refs.push(Reference {
                source: "github".to_string(),
                raw: cap[0].to_string(),
                id: cap[1].to_string(),
            });
        }

        // Match full GitHub URLs
        let url_re = Regex::new(r"https://github\.com/[^/]+/[^/]+/(issues|pull)/(\d+)").unwrap();
        for cap in url_re.captures_iter(text) {
            refs.push(Reference {
                source: "github".to_string(),
                raw: cap[0].to_string(),
                id: cap[2].to_string(),
            });
        }

        // Dedupe by id
        refs.sort_by(|a, b| a.id.cmp(&b.id));
        refs.dedup_by(|a, b| a.id == b.id);

        refs
    }

    async fn fetch_reference(&self, reference: &Reference) -> Result<Option<ContextItem>> {
        let number: u64 = reference.id.parse().context("Invalid issue number")?;

        // Try as PR first, fall back to issue
        if let Ok(pr) = self.fetch_pr(number).await {
            return Ok(Some(ContextItem {
                source: "github".to_string(),
                item_type: "pr".to_string(),
                id: reference.id.clone(),
                title: pr.title,
                body: pr.body,
                url: pr.html_url,
                author: Some(pr.user.login),
                created_at: Some(pr.created_at),
            }));
        }

        if let Ok(issue) = self.fetch_issue(number).await {
            return Ok(Some(ContextItem {
                source: "github".to_string(),
                item_type: "issue".to_string(),
                id: reference.id.clone(),
                title: issue.title,
                body: issue.body,
                url: issue.html_url,
                author: Some(issue.user.login),
                created_at: Some(issue.created_at),
            }));
        }

        Ok(None)
    }

    async fn search(&self, _query: &str) -> Result<Vec<ContextItem>> {
        // Could implement GitHub search API here
        Ok(vec![])
    }

    fn is_available(&self) -> bool {
        self.owner.is_some() && self.repo.is_some()
    }
}
