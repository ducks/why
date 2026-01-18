use anyhow::{Context, Result};
use async_trait::async_trait;
use regex::Regex;
use serde::Deserialize;

use super::{ContextItem, ContextSource, Reference};

pub struct DiscourseSource {
    base_url: String,
    api_key: Option<String>,
    api_username: Option<String>,
    client: reqwest::Client,
}

#[derive(Debug, Deserialize)]
struct Topic {
    id: u64,
    title: String,
    slug: String,
    created_at: String,
    posts_count: u64,
    #[serde(default)]
    post_stream: Option<PostStream>,
}

#[derive(Debug, Deserialize)]
struct PostStream {
    posts: Vec<Post>,
}

#[derive(Debug, Deserialize)]
struct Post {
    id: u64,
    username: String,
    cooked: String,
    raw: Option<String>,
    created_at: String,
}

#[derive(Debug, Deserialize)]
struct SearchResult {
    topics: Option<Vec<SearchTopic>>,
    posts: Option<Vec<SearchPost>>,
}

#[derive(Debug, Deserialize)]
struct SearchTopic {
    id: u64,
    title: String,
    slug: String,
    created_at: String,
}

#[derive(Debug, Deserialize)]
struct SearchPost {
    id: u64,
    topic_id: u64,
    username: String,
    blurb: String,
}

impl DiscourseSource {
    pub fn new(
        base_url: String,
        api_key: Option<String>,
        api_username: Option<String>,
    ) -> Self {
        // Normalize URL (remove trailing slash)
        let base_url = base_url.trim_end_matches('/').to_string();

        Self {
            base_url,
            api_key,
            api_username,
            client: reqwest::Client::new(),
        }
    }

    /// Create from environment variables
    pub fn from_env() -> Option<Self> {
        let base_url = std::env::var("DISCOURSE_URL").ok()?;
        let api_key = std::env::var("DISCOURSE_API_KEY").ok();
        let api_username = std::env::var("DISCOURSE_API_USERNAME").ok();

        Some(Self::new(base_url, api_key, api_username))
    }

    async fn fetch_topic(&self, id: u64) -> Result<Topic> {
        let url = format!("{}/t/{}.json", self.base_url, id);

        let mut req = self.client.get(&url);

        if let (Some(key), Some(username)) = (&self.api_key, &self.api_username) {
            req = req
                .header("Api-Key", key)
                .header("Api-Username", username);
        }

        let response = req.send().await.context("Failed to fetch topic")?;

        if !response.status().is_success() {
            anyhow::bail!("Discourse API error: {}", response.status());
        }

        response.json().await.context("Failed to parse topic")
    }

    async fn search_topics(&self, query: &str) -> Result<Vec<SearchTopic>> {
        let url = format!("{}/search.json", self.base_url);

        let mut req = self.client.get(&url).query(&[("q", query)]);

        if let (Some(key), Some(username)) = (&self.api_key, &self.api_username) {
            req = req
                .header("Api-Key", key)
                .header("Api-Username", username);
        }

        let response = req.send().await.context("Failed to search")?;

        if !response.status().is_success() {
            anyhow::bail!("Discourse API error: {}", response.status());
        }

        let result: SearchResult = response.json().await.context("Failed to parse search")?;
        Ok(result.topics.unwrap_or_default())
    }

    fn topic_url(&self, id: u64, slug: &str) -> String {
        format!("{}/t/{}/{}", self.base_url, slug, id)
    }
}

#[async_trait]
impl ContextSource for DiscourseSource {
    fn name(&self) -> &str {
        "discourse"
    }

    fn detect_references(&self, text: &str) -> Vec<Reference> {
        let mut refs = Vec::new();

        // Match topic URLs: https://discourse.example.com/t/slug/123
        let escaped_base = regex::escape(&self.base_url);
        let topic_pattern = format!(r"{}/t/[^/]+/(\d+)", escaped_base);
        if let Ok(topic_re) = Regex::new(&topic_pattern) {
            for cap in topic_re.captures_iter(text) {
                refs.push(Reference {
                    source: "discourse".to_string(),
                    raw: cap[0].to_string(),
                    id: cap[1].to_string(),
                });
            }
        }

        // Match short topic references: topic#123 or discourse#123
        let short_re = Regex::new(r"(?:topic|discourse)#(\d+)").unwrap();
        for cap in short_re.captures_iter(text) {
            refs.push(Reference {
                source: "discourse".to_string(),
                raw: cap[0].to_string(),
                id: cap[1].to_string(),
            });
        }

        // Dedupe by id
        refs.sort_by(|a, b| a.id.cmp(&b.id));
        refs.dedup_by(|a, b| a.id == b.id);

        refs
    }

    async fn fetch_reference(&self, reference: &Reference) -> Result<Option<ContextItem>> {
        let id: u64 = reference.id.parse().context("Invalid topic ID")?;

        match self.fetch_topic(id).await {
            Ok(topic) => {
                // Get first post content if available
                let (body, author) = if let Some(ps) = topic.post_stream {
                    let first_post = ps.posts.into_iter().next();
                    let body = first_post
                        .as_ref()
                        .and_then(|p| p.raw.clone().or(Some(html_to_text(&p.cooked))));
                    let author = first_post.map(|p| p.username);
                    (body, author)
                } else {
                    (None, None)
                };

                Ok(Some(ContextItem {
                    source: "discourse".to_string(),
                    item_type: "topic".to_string(),
                    id: reference.id.clone(),
                    title: topic.title,
                    body,
                    url: self.topic_url(topic.id, &topic.slug),
                    author,
                    created_at: Some(topic.created_at),
                }))
            }
            Err(_) => Ok(None),
        }
    }

    async fn search(&self, query: &str) -> Result<Vec<ContextItem>> {
        let topics = self.search_topics(query).await?;

        Ok(topics
            .into_iter()
            .take(5) // Limit results
            .map(|t| ContextItem {
                source: "discourse".to_string(),
                item_type: "topic".to_string(),
                id: t.id.to_string(),
                title: t.title,
                body: None,
                url: self.topic_url(t.id, &t.slug),
                author: None,
                created_at: Some(t.created_at),
            })
            .collect())
    }

    fn is_available(&self) -> bool {
        !self.base_url.is_empty()
    }
}

/// Simple HTML to text conversion (strips tags)
fn html_to_text(html: &str) -> String {
    let tag_re = Regex::new(r"<[^>]+>").unwrap();
    let text = tag_re.replace_all(html, "");
    // Decode common entities
    text.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .trim()
        .to_string()
}
