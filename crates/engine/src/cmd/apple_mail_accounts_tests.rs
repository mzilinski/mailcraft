// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Accounts from Apple Mail: what the system's list comes to, with made-up accounts only.

use serde_json::json;

use super::apple_mail_accounts::{MAX_ACCOUNTS, answer, parse_rows};

const NOW: i64 = 1_790_000_000;

#[test]
fn takes_mail_accounts_and_nothing_else() {
    let rows = r#"[
        {"type":"com.apple.account.Google","description":"Google","username":"ada@example.org","active":1},
        {"type":"com.apple.account.Exchange","description":"Work","username":"bo@example.com","active":0},
        {"type":"com.apple.account.IMAP","description":"School","username":"cy","active":1},
        {"type":"com.apple.account.CalDAV","description":"Cal","username":"cy@example.org","active":1},
        42
    ]"#;
    let found = parse_rows(rows).unwrap();
    let kinds: Vec<_> = found.iter().map(|f| f.kind).collect();
    assert_eq!(kinds, ["google", "exchange", "imap"]);
    assert_eq!(found[0].email.as_deref(), Some("ada@example.org"));
    assert!(found[0].active && !found[1].active);
    // A bare user name is not offered as an address.
    assert_eq!(found[2].email, None);
    assert_eq!(found[2].username, "cy");
}

#[test]
fn text_from_the_system_is_made_harmless() {
    let rows = json!([{"type": "com.apple.account.IMAP", "description": "a\nb\u{0}c", "username": "x@y\n.example", "active": 1}]).to_string();
    let found = parse_rows(&rows).unwrap();
    assert_eq!(found[0].name, "a b c");
    assert_eq!(found[0].email, None);
    let long = json!([{"type": "com.apple.account.IMAP", "description": "é".repeat(1000), "username": "u", "active": 1}]).to_string();
    assert_eq!(parse_rows(&long).unwrap()[0].name.chars().count(), 200);
}

#[test]
fn hostile_documents_are_errors_or_empty() {
    assert!(parse_rows("").unwrap().is_empty());
    assert!(parse_rows("[]").unwrap().is_empty());
    for bad in ["{", "null", "{\"a\":1}", "\"x\"", "[[[["] {
        let _ = parse_rows(bad);
    }
    assert!(parse_rows("{\"a\":1}").is_err());
    let many = json!(
        (0..MAX_ACCOUNTS + 50)
            .map(|i| json!({"type": "com.apple.account.IMAP", "description": i.to_string(), "username": "u", "active": 1}))
            .collect::<Vec<_>>()
    );
    assert_eq!(parse_rows(&many.to_string()).unwrap().len(), MAX_ACCOUNTS);
}

#[test]
fn says_which_exist_here_already() {
    let mut s = crate::Session::at(crate::sample::mailbox(NOW, 0), NOW, 0);
    s.run("account.add", &json!({"email": "ada@example.org", "incoming": {"host": "imap.example.org"}})).unwrap();
    let found = parse_rows(
        r#"[{"type":"com.apple.account.Google","description":"G","username":"Ada@Example.org","active":1},
            {"type":"com.apple.account.Google","description":"H","username":"new@example.org","active":1}]"#,
    )
    .unwrap();
    let a = answer(&s.mailbox, &found);
    assert_eq!(a["accounts"][0]["added"], true);
    assert_eq!(a["accounts"][1]["added"], false);
}
