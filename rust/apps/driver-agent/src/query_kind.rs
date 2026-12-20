pub fn is_query(text: &str) -> bool {
    let first = superlink_sql::tokenize(text)
        .into_iter()
        .find(|t| t.kind != superlink_sql::TokenKind::Comment && !t.text.trim().is_empty())
        .map(|t| t.text.to_ascii_uppercase())
        .unwrap_or_default();
    matches!(
        first.as_str(),
        "SELECT" | "WITH" | "EXPLAIN" | "SHOW" | "DESCRIBE" | "DESC"
    )
}
