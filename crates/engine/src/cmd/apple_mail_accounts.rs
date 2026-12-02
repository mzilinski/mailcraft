// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! File › Info › Add Account, from Apple Mail: the mail accounts set up in macOS (System
//! Settings › Internet Accounts, which Apple Mail uses), offered as suggestions for the wizard.
//!
//! Only what the system keeps in the open about an account is read: its kind, the name it is
//! given, and its user name. No password, token or server is read, and nothing is copied into
//! the mailbox: the owner picks one, the wizard opens with its address filled in, and the mail
//! comes from the server as for any account. The list is the system's data, read from its
//! account database through the `sqlite3` program macOS ships (read-only, no shell, at most
//! [`MAX_ACCOUNTS`] rows), and everything in it is cut to size and stripped of control
//! characters. Elsewhere than macOS the command answers with an error that says so.

use mailcraft_model::Mailbox;
use serde_json::{Value, json};

use super::fail;
use crate::{CmdError, CmdResult, CommandSpec, Session};

/// Most accounts taken from the system.
pub const MAX_ACCOUNTS: usize = 200;
/// Longest a name or user name is kept, in characters.
const MAX_TEXT: usize = 200;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("account.appleMailAccounts", "Accounts from Apple Mail", "File › Info", run)
            .pure()
            .params(r#"{} — the mail accounts macOS has set up (the ones Apple Mail uses), as suggestions for `account.add`: {"accounts": [{"kind": "google"|"exchange"|"imap", "name": string, "username": string, "email": string | null (the user name when it is an address; an IMAP account is often only a user name, which the owner completes), "active": bool (switched on for mail in the system), "added": bool (an account with that address exists here already)}]}. Reads names only, never a password or a server; nothing is added. macOS only"#),
    ]
}

/// One account of the system, as far as MailCraft takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub kind: &'static str,
    pub name: String,
    pub username: String,
    pub email: Option<String>,
    pub active: bool,
}

/// What the account database calls the kinds of mail account.
fn kind_of(identifier: &str) -> Option<&'static str> {
    match identifier {
        "com.apple.account.Google" => Some("google"),
        "com.apple.account.Exchange" => Some("exchange"),
        "com.apple.account.IMAP" => Some("imap"),
        _ => None,
    }
}

/// Text from the system as one short line: control characters become spaces, the ends are
/// trimmed, and it is cut at a character boundary.
fn tidy(raw: &str) -> String {
    let s: String = raw.chars().map(|c| if c.is_control() { ' ' } else { c }).take(MAX_TEXT).collect();
    s.trim().to_string()
}

/// `name@domain`, with no space, one `@`, a dot in the domain: what the wizard would take as an
/// address. Anything else is not offered as one.
fn address_of(text: &str) -> Option<String> {
    let (local, domain) = text.split_once('@')?;
    let ok = !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !text.chars().any(|c| c.is_whitespace() || c.is_control());
    ok.then(|| text.to_string())
}

/// The accounts in what `sqlite3 -json` printed for [`QUERY`]: an array of
/// `{"type", "description", "username", "active"}`. Rows of other kinds, or that are no object,
/// are left out; a document that isn't an array is an error.
pub fn parse_rows(json_text: &str) -> Result<Vec<Found>, CmdError> {
    // An empty result prints nothing at all.
    if json_text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let rows: Value = serde_json::from_str(json_text).map_err(|_| fail("the system's account list couldn't be read"))?;
    let rows = rows.as_array().ok_or_else(|| fail("the system's account list couldn't be read"))?;
    let mut out = Vec::new();
    for row in rows.iter().take(MAX_ACCOUNTS) {
        let text = |k: &str| row.get(k).and_then(Value::as_str).map(tidy).unwrap_or_default();
        let Some(kind) = kind_of(&text("type")) else { continue };
        let username = text("username");
        let mut name = text("description");
        if name.is_empty() {
            name = username.clone();
        }
        let active = row.get("active").map(|a| a.as_i64() == Some(1) || a.as_bool() == Some(true)).unwrap_or(false);
        out.push(Found { kind, name, email: address_of(&username), username, active });
    }
    Ok(out)
}

/// The query run against the system's account database.
#[cfg(all(target_os = "macos", not(test)))]
const QUERY: &str = "select t.ZIDENTIFIER as type, a.ZACCOUNTDESCRIPTION as description, a.ZUSERNAME as username, a.ZACTIVE as active \
     from ZACCOUNT a join ZACCOUNTTYPE t on a.ZACCOUNTTYPE = t.Z_PK \
     where t.ZIDENTIFIER in ('com.apple.account.Google', 'com.apple.account.Exchange', 'com.apple.account.IMAP') \
     and a.ZPARENTACCOUNT is null order by a.Z_PK limit 200";

/// The system's mail accounts. The database is opened read-only by the `sqlite3` that macOS
/// ships, started without a shell.
#[cfg(all(target_os = "macos", not(test)))]
pub fn read_system() -> Result<Vec<Found>, CmdError> {
    use std::process::{Command, Stdio};
    let home = std::env::var_os("HOME").ok_or_else(|| fail("no home folder"))?;
    let db = std::path::Path::new(&home).join("Library/Accounts/Accounts4.sqlite");
    let out = Command::new("/usr/bin/sqlite3")
        .arg("-readonly")
        .arg("-json")
        .arg(&db)
        .arg(QUERY)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| fail("the system's accounts can't be read here"))?;
    if !out.status.success() {
        return Err(fail("the system's accounts can't be read (MailCraft may need Full Disk Access in System Settings › Privacy & Security)"));
    }
    // Hostile in size, whatever the source: cut before it is parsed.
    let text = String::from_utf8_lossy(out.stdout.get(..1 << 20).unwrap_or(&out.stdout)).into_owned();
    parse_rows(&text)
}

#[cfg(any(not(target_os = "macos"), test))]
pub fn read_system() -> Result<Vec<Found>, CmdError> {
    // (Tests never read the real accounts of whoever runs them.)
    Err(fail("accounts from Apple Mail can be read on macOS only"))
}

/// The suggestions as the command answers them, with `added` saying which exist here already.
pub fn answer(mb: &Mailbox, found: &[Found]) -> Value {
    let list: Vec<Value> = found
        .iter()
        .map(|f| {
            let added = f.email.as_deref().is_some_and(|e| mb.accounts.iter().any(|a| a.email.eq_ignore_ascii_case(e)));
            json!({"kind": f.kind, "name": f.name, "username": f.username, "email": f.email, "active": f.active, "added": added})
        })
        .collect();
    json!({"accounts": list})
}

fn run(s: &mut Session, _v: &Value) -> CmdResult {
    let found = read_system()?;
    Ok(answer(&s.mailbox, &found))
}
