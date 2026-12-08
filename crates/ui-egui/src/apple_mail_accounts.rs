// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Add Account › Use an account from Apple Mail (macOS): the mail accounts set up in the system
//! (System Settings › Internet Accounts, which Apple Mail uses), offered as addresses for the
//! wizard. The host reads them off the UI thread, only when the owner asks, and only names and
//! addresses: no password, token or server, and nothing is added by reading them. Like the GNOME
//! accounts ([`crate::gnome_accounts`]) this is the window's and the host's alone: no command of
//! the engine, so neither a script nor an agent can list the system's accounts.

use std::sync::mpsc::{Receiver, TryRecvError};

/// One mail account of the system, as far as MailCraft takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The system's kind of account: `google`, `exchange`, `imap`, `yahoo`, `outlook`, `aol`.
    pub kind: &'static str,
    /// The name the owner gave it in the system (its address when it has none).
    pub name: String,
    pub username: String,
    /// Its address, when the system keeps one; an IMAP account is often only a user name.
    pub email: Option<String>,
    /// Mail is switched on for it in System Settings.
    pub mail_on: bool,
}

/// Why the accounts couldn't be read. Never the system's own text, which may name accounts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// macOS keeps the account list behind Full Disk Access, which MailCraft hasn't.
    NoAccess,
    /// Anything else: the program that reads it failed, took too long, or said too much.
    Failed,
}

pub type Reading = Result<Vec<Found>, ReadError>;
/// Read the system's accounts on a worker; the answer arrives once through the channel.
pub type Read = Box<dyn Fn() -> Receiver<Reading>>;

/// The address in `raw`, whole, when the wizard takes it as one (`account_setup::address`):
/// what the system says is offered as an address only then.
pub fn address(raw: &str) -> Option<String> {
    crate::account_setup::address(raw).map(|(text, _)| text.to_string())
}

/// Most accounts shown.
pub const MOST: usize = 200;

/// The wizard's state of it: not asked, being read, or read.
#[derive(Default)]
pub(crate) struct Suggestions {
    rx: Option<Receiver<Reading>>,
    pub(crate) read: Option<Reading>,
}

impl Suggestions {
    /// Start reading, unless it is being read already.
    pub(crate) fn ask(&mut self, read: &Read) {
        if self.rx.is_none() {
            self.read = None;
            self.rx = Some(read());
        }
    }

    pub(crate) fn reading(&self) -> bool {
        self.rx.is_some()
    }

    /// Take the answer when it has come. A worker that went away without one failed.
    pub(crate) fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        let read = match rx.try_recv() {
            Ok(read) => read,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(ReadError::Failed),
        };
        self.rx = None;
        self.read = Some(read.map(|mut list| {
            list.truncate(MOST);
            list
        }));
    }
}
