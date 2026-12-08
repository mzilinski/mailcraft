// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Add Account › Use an account from Apple Mail: offered only where the host reads the system's
//! accounts, read only on the owner's click, and only an address is taken from it.

use std::sync::atomic::AtomicUsize;

use super::*;
use crate::apple_mail_accounts::{Found, ReadError, Reading};

fn found(name: &str, username: &str, email: Option<&str>, mail_on: bool) -> Found {
    Found { kind: "imap", name: name.into(), username: username.into(), email: email.map(str::to_string), mail_on }
}

/// A host that answers `answer` each time it is asked; the count is how often it was.
fn host(app: &mut MailApp, answer: Reading) -> Arc<AtomicUsize> {
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    app.services.apple_mail_accounts = Some(Box::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        tx.send(answer.clone()).unwrap();
        rx
    }));
    asked
}

fn click_link(h: &mut Harness<'static, MailApp>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(5);
}

#[test]
fn without_a_host_that_reads_them_nothing_is_offered() {
    let h = open(app(false), json!({}));
    assert!(!says(&h, "Apple Mail"));
}

#[test]
fn they_are_read_only_when_asked_and_a_click_fills_in_the_address() {
    let mut a = app(true);
    a.execute("account.add", json!({"email": "here@example.org"})).unwrap();
    let asked = host(
        &mut a,
        Ok(vec![
            found("Work", "ada@example.org", Some("ada@example.org"), true),
            found("Old", "bo@example.org", Some("bo@example.org"), false),
            found("School", "cy", None, true),
            found("", "here@example.org", Some("HERE@example.org"), true),
        ]),
    );
    let before = addresses_of(&a);
    let mut h = open(a, json!({}));
    assert_eq!(asked.load(Ordering::Relaxed), 0, "the dialog alone reads nothing");
    click_link(&mut h, "Use an account from Apple Mail");
    assert_eq!(asked.load(Ordering::Relaxed), 1);
    assert!(says(&h, "Work (ada@example.org)"));
    assert!(says(&h, "Old (bo@example.org), mail switched off in System Settings"));
    // A user name alone is shown, not offered; one already here is said so, not offered.
    assert!(says(&h, "School (cy)"));
    assert!(says(&h, "HERE@example.org: already added"));
    click_link(&mut h, "Work (ada@example.org)");
    assert_eq!(wizard(&h).unwrap().email, "ada@example.org");
    assert_eq!(page(&h), Some(Page::Address));
    assert_eq!(addresses(&h), before, "nothing is added by it");
    assert_eq!(asked.load(Ordering::Relaxed), 1);
}

fn addresses_of(a: &MailApp) -> Vec<String> {
    a.session.mailbox.accounts.iter().map(|a| a.email.clone()).collect()
}

#[test]
fn a_refusal_says_what_to_do_in_the_interface_language_and_can_be_tried_again() {
    let mut a = app(false);
    let asked = host(&mut a, Err(ReadError::NoAccess));
    let mut h = open(a, json!({}));
    click_link(&mut h, "Use an account from Apple Mail");
    assert!(says(&h, "Full Disk Access"));
    click_link(&mut h, "Try again");
    assert_eq!(asked.load(Ordering::Relaxed), 2);
    let mut a = app(false);
    host(&mut a, Err(ReadError::Failed));
    let mut h = open(a, json!({}));
    click_link(&mut h, "Use an account from Apple Mail");
    assert!(says(&h, "couldn't be read") && !says(&h, "Full Disk Access"));
    let mut a = app(false);
    host(&mut a, Ok(Vec::new()));
    let mut h = open(a, json!({}));
    click_link(&mut h, "Use an account from Apple Mail");
    assert!(says(&h, "Apple Mail has no mail accounts set up."));
}
