use anyhow::{Context, Result};
use serde::Deserialize;

pub struct GitHubClient {
    token: String,
    client: reqwest::Client,
}

#[derive(Debug, Deserialize)]
pub struct Issue {
    pub number: u64,
    pub title: String,
    pub body: Option<String>,
    pub state: String,
    pub html_url: String,
    pub user: User,
    pub labels: Vec<Label>,
    pub created_at: String,
    pub closed_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub body: Option<String>,
    pub state: String,
    pub html_url: String,
    pub user: User,
    pub merged: Option<bool>,
    pub merged_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
pub struct User {
    pub login: String,
}

#[derive(Debug, Deserialize)]
pub struct Label {
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct SearchResult<T> {
    pub total_count: u64,
    pub items: Vec<T>,
}

impl GitHubClient {
    pub fn new(token: String) -> Self {
        Self {
            token,
            client: reqwest::Client::new(),
        }
    }

    /// Fetch an issue by number
    pub async fn get_issue(&self, owner: &str, repo: &str, number: u64) -> Result<Issue> {
        let url = format!(
            "https://api.github.com/repos/{}/{}/issues/{}",
            owner, repo, number
        );

        let response = self
            .client
            .get(&url)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("User-Agent", "why-cli")
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .context("Failed to fetch issue")?;

        if !response.status().is_success() {
            anyhow::bail!("GitHub API error: {}", response.status());
        }

        response.json().await.context("Failed to parse issue")
    }

    /// Fetch a pull request by number
    pub async fn get_pull_request(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<PullRequest> {
        let url = format!(
            "https://api.github.com/repos/{}/{}/pulls/{}",
            owner, repo, number
        );

        let response = self
            .client
            .get(&url)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("User-Agent", "why-cli")
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .context("Failed to fetch pull request")?;

        if !response.status().is_success() {
            // PRs might be issues, try that
            anyhow::bail!("GitHub API error: {}", response.status());
        }

        response
            .json()
            .await
            .context("Failed to parse pull request")
    }

    /// Search for commits mentioning a specific commit hash
    pub async fn search_prs_for_commit(
        &self,
        owner: &str,
        repo: &str,
        commit_hash: &str,
    ) -> Result<Vec<PullRequest>> {
        let url = format!(
            "https://api.github.com/repos/{}/{}/commits/{}/pulls",
            owner, repo, commit_hash
        );

        let response = self
            .client
            .get(&url)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("User-Agent", "why-cli")
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .context("Failed to search PRs")?;

        if !response.status().is_success() {
            return Ok(vec![]);
        }

        response.json().await.context("Failed to parse PR search")
    }

    /// Try to fetch as issue first, then as PR
    pub async fn get_issue_or_pr(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<IssueOrPr> {
        // GitHub's issues endpoint returns both issues and PRs
        match self.get_issue(owner, repo, number).await {
            Ok(issue) => {
                // Check if it's actually a PR by trying to fetch PR details
                if let Ok(pr) = self.get_pull_request(owner, repo, number).await {
                    Ok(IssueOrPr::PullRequest(pr))
                } else {
                    Ok(IssueOrPr::Issue(issue))
                }
            }
            Err(e) => Err(e),
        }
    }
}

#[derive(Debug)]
pub enum IssueOrPr {
    Issue(Issue),
    PullRequest(PullRequest),
}

impl IssueOrPr {
    pub fn title(&self) -> &str {
        match self {
            IssueOrPr::Issue(i) => &i.title,
            IssueOrPr::PullRequest(pr) => &pr.title,
        }
    }

    pub fn body(&self) -> Option<&str> {
        match self {
            IssueOrPr::Issue(i) => i.body.as_deref(),
            IssueOrPr::PullRequest(pr) => pr.body.as_deref(),
        }
    }

    pub fn number(&self) -> u64 {
        match self {
            IssueOrPr::Issue(i) => i.number,
            IssueOrPr::PullRequest(pr) => pr.number,
        }
    }

    pub fn url(&self) -> &str {
        match self {
            IssueOrPr::Issue(i) => &i.html_url,
            IssueOrPr::PullRequest(pr) => &pr.html_url,
        }
    }

    pub fn type_name(&self) -> &str {
        match self {
            IssueOrPr::Issue(_) => "issue",
            IssueOrPr::PullRequest(_) => "PR",
        }
    }
}
