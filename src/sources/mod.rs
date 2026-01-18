use anyhow::Result;
use async_trait::async_trait;

pub mod discourse;
pub mod github;

/// A piece of context found from an external source
#[derive(Debug, Clone)]
pub struct ContextItem {
    /// The source this came from (e.g., "github", "discourse", "slack")
    pub source: String,
    /// Type of item (e.g., "issue", "pr", "topic", "message")
    pub item_type: String,
    /// Unique identifier within the source
    pub id: String,
    /// Display title
    pub title: String,
    /// Optional body/description
    pub body: Option<String>,
    /// URL to the item
    pub url: String,
    /// Author/creator
    pub author: Option<String>,
    /// When it was created
    pub created_at: Option<String>,
}

/// A reference detected in text that points to an external source
#[derive(Debug, Clone)]
pub struct Reference {
    /// The source this reference belongs to
    pub source: String,
    /// The raw reference text (e.g., "#123", "topic/456")
    pub raw: String,
    /// Parsed identifier
    pub id: String,
}

/// Trait for pluggable context sources
#[async_trait]
pub trait ContextSource: Send + Sync {
    /// Name of this source (e.g., "github", "discourse")
    fn name(&self) -> &str;

    /// Detect references in text that this source can handle
    fn detect_references(&self, text: &str) -> Vec<Reference>;

    /// Fetch context for a specific reference
    async fn fetch_reference(&self, reference: &Reference) -> Result<Option<ContextItem>>;

    /// Search for items matching a query (e.g., commit message keywords)
    async fn search(&self, query: &str) -> Result<Vec<ContextItem>>;

    /// Check if this source is configured and available
    fn is_available(&self) -> bool;
}

/// Registry of all configured context sources
pub struct SourceRegistry {
    sources: Vec<Box<dyn ContextSource>>,
}

impl SourceRegistry {
    pub fn new() -> Self {
        Self {
            sources: Vec::new(),
        }
    }

    pub fn register(&mut self, source: Box<dyn ContextSource>) {
        if source.is_available() {
            self.sources.push(source);
        }
    }

    /// Detect all references in text across all sources
    pub fn detect_references(&self, text: &str) -> Vec<Reference> {
        let mut refs = Vec::new();
        for source in &self.sources {
            refs.extend(source.detect_references(text));
        }
        refs
    }

    /// Fetch context for all detected references
    pub async fn fetch_all_references(&self, references: &[Reference]) -> Vec<ContextItem> {
        let mut items = Vec::new();

        for reference in references {
            for source in &self.sources {
                if source.name() == reference.source {
                    if let Ok(Some(item)) = source.fetch_reference(reference).await {
                        items.push(item);
                    }
                    break;
                }
            }
        }

        items
    }

    /// Search all sources for a query
    pub async fn search_all(&self, query: &str) -> Vec<ContextItem> {
        let mut items = Vec::new();

        for source in &self.sources {
            if let Ok(results) = source.search(query).await {
                items.extend(results);
            }
        }

        items
    }

    pub fn available_sources(&self) -> Vec<&str> {
        self.sources.iter().map(|s| s.name()).collect()
    }
}

impl Default for SourceRegistry {
    fn default() -> Self {
        Self::new()
    }
}
