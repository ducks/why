# why

A CLI tool that answers "why is this code like this?"

When you're dropped into an unfamiliar codebase, the hardest question is often
"why was this decision made?" The answer is scattered across git blame, old
PRs, commit messages, and issue trackers. `why` gathers this context and
synthesizes a narrative.

## Installation

```bash
cargo install --path .
```

Or with nix:

```bash
nix-shell --run "cargo build --release"
cp target/release/why ~/.local/bin/
```

## Usage

```bash
# Analyze an entire file
why src/main.rs

# Focus on a specific line
why src/main.rs --line 42

# Analyze a range of lines
why src/main.rs --range 100-150

# Show raw data instead of narrative
why src/main.rs --raw

# With GitHub API access for richer context
GITHUB_TOKEN=ghp_xxx why src/main.rs
```

## Example Output

```
Analyzing app/models/user.rb:100-120

Found 6 unique commits touch this code
The Story
=========

This code was first introduced by Jeff Atwood on 2020-05-22.
The initial commit said: "Revert "Merge branch 'master'""

Since then, it has been modified 5 time(s):

  • FIX: do not send rejection emails to auto-deleted reviewable users (#12160) (2021-02-22)
    by Arpit Jalan
    Type: Bug fix

  • DEV: Apply syntax_tree formatting to `app/*` (2023-01-09)
    by David Taylor

  • SECURITY: Limit name field length of TOTP authenticators (2023-09-12)
    by OsamaSayegh
    Type: Security

Related References
==================

  github: #12160, #24623

Summary
=======

This code has been touched by 6 contributor(s) over 6 commit(s),
from 2020-05-22 to 2023-11-29.

Key contributors:
  • Arpit Jalan (1 commit)
  • Jeff Atwood (1 commit)
  • Michael Brown (1 commit)
```

## Features

- Git blame parsing with line range support
- Commit history traversal
- Automatic categorization (bug fix, feature, refactor, security, etc.)
- PR/issue reference extraction (#123, full URLs, JIRA-style)
- GitHub API integration for fetching issue/PR details
- Narrative synthesis that tells the story of code evolution

## GitHub Token

For richer context, set a GitHub token:

```bash
export GITHUB_TOKEN=ghp_your_token_here
```

This enables:
- Fetching issue/PR titles and descriptions
- Finding PRs associated with commits
- Linking to full discussions

## How It Works

1. Runs `git blame` on the target file/lines
2. Collects unique commits that touched this code
3. Parses commit messages for references (#123, URLs, JIRA keys)
4. Optionally fetches GitHub context via API
5. Synthesizes a narrative explaining the code's history

## License

MIT
