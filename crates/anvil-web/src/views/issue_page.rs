use anvil_client::look::issue_opener;
use anvil_client::{AnvilClient, ClientError, Issue, IssueComment, PR_TIMELINE_EVENT_LIMIT};

/// An issue, its comments and who opened it.
pub type IssuePage = (
    Issue,
    Result<Vec<IssueComment>, ClientError>,
    Option<String>,
);

/// Loads everything that the issue page shows. Missing comments or events do not hide the issue.
pub async fn load(client: &AnvilClient, repo: &str, number: u64) -> Result<IssuePage, ClientError> {
    let (issue, comments, events) = tokio::join!(
        client.get_issue(repo, number),
        client.list_issue_comments(repo, number),
        client.list_events(Some(repo), PR_TIMELINE_EVENT_LIMIT)
    );
    let opener = issue_opener(&events.unwrap_or_default(), number);
    Ok((issue?, comments, opener))
}
