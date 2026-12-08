// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The wizard's state of the system's accounts: one reading at a time, a worker that goes away
//! fails it, and no more than [`MOST`] are kept.

use std::sync::mpsc::channel;

use crate::apple_mail_accounts::{Found, MOST, Read, ReadError, Suggestions, address};

fn found(i: usize) -> Found {
    Found { kind: "imap", name: i.to_string(), username: "u".into(), email: None, mail_on: true }
}

#[test]
fn a_worker_that_goes_away_without_an_answer_failed() {
    let read: Read = Box::new(|| channel().1);
    let mut s = Suggestions::default();
    s.ask(&read);
    assert!(s.reading());
    s.poll();
    assert!(!s.reading());
    assert_eq!(s.read, Some(Err(ReadError::Failed)));
}

#[test]
fn one_reading_at_a_time_and_never_more_than_most() {
    let (tx, rx) = channel();
    let rx = std::cell::RefCell::new(Some(rx));
    let mut s = Suggestions::default();
    let read: Read = Box::new(move || channel().1);
    // The first through a channel kept open, so that it is still being read when asked again.
    s.ask(&(Box::new(move || rx.borrow_mut().take().unwrap_or_else(|| channel().1)) as Read));
    s.poll();
    assert!(s.reading());
    s.ask(&read);
    assert!(s.reading(), "asking again while it is read starts nothing");
    tx.send(Ok((0..MOST + 5).map(found).collect())).unwrap();
    s.poll();
    assert_eq!(s.read.as_ref().unwrap().as_ref().unwrap().len(), MOST);
}

#[test]
fn an_address_is_whatever_the_wizard_takes_whole() {
    assert_eq!(address(" ada@example.org ").as_deref(), Some("ada@example.org"));
    for no in ["ada", "a@b..org", "a@bücher.de", "a b@example.org", ""] {
        assert_eq!(address(no), None, "{no}");
    }
}
