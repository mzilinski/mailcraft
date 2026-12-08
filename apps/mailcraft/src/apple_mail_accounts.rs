// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! macOS: the mail accounts set up in the system (System Settings › Internet Accounts, which
//! Apple Mail uses), read for Add Account › Use an account from Apple Mail
//! ([`mailcraft_ui_egui::apple_mail_accounts`]).
//!
//! Only what the system keeps in the open about an account is read: its kind, the name it is
//! given, its user name, its address, and whether mail is switched on for it. No password, token
//! or server is read, and nothing is copied into the mailbox. The list is read from the system's
//! account database by the `sqlite3` program macOS ships: read-only, in safe mode, without a
//! shell or a start-up file, given a time and a size it may not pass. What it prints is hostile
//! like anything from outside: cut to size, stripped of control characters, and an address is
//! offered only when the wizard would take it as one.

use mailcraft_ui_egui::apple_mail_accounts::{Found, MOST, ReadError, Reading};
use serde_json::Value;

/// Longest a name or user name is kept, in characters.
const MAX_TEXT: usize = 200;
/// Most bytes of an archived property that are looked at.
const MAX_ARCHIVE: usize = 64 * 1024;
/// Most bytes `sqlite3` may print: well over what [`QUERY`]'s 200 capped rows come to.
#[cfg(target_os = "macos")]
const MAX_OUT: usize = 4 << 20;
/// Longest `sqlite3` may take.
#[cfg(target_os = "macos")]
const TIME: std::time::Duration = std::time::Duration::from_secs(10);

/// The system's kinds of mail account, by what its account database calls them. iCloud is left
/// out: its account's user name is the Apple Account, which need not be its mail address.
fn kind_of(identifier: &str) -> Option<&'static str> {
    match identifier {
        "com.apple.account.Google" => Some("google"),
        "com.apple.account.Exchange" => Some("exchange"),
        "com.apple.account.IMAP" => Some("imap"),
        "com.apple.account.Yahoo" => Some("yahoo"),
        "com.apple.account.Hotmail" => Some("outlook"),
        "com.apple.account.aol" => Some("aol"),
        _ => None,
    }
}

/// Text from the system as one short line: control characters become spaces, it is cut at a
/// character boundary, and the ends are trimmed. For what is shown, never for an address.
fn tidy(raw: &str) -> String {
    let s: String = raw.chars().map(|c| if c.is_control() { ' ' } else { c }).take(MAX_TEXT).collect();
    s.trim().to_string()
}

/// The address in `raw`, whole, when the wizard would take it as one; anything else (cut, two
/// `@`, a domain that isn't one) is not offered as an address.
fn address_of(raw: &str) -> Option<String> {
    mailcraft_ui_egui::apple_mail_accounts::address(raw)
}

/// Bytes from hex text; `None` when it isn't hex or is over [`MAX_ARCHIVE`] bytes.
fn unhex(h: &str) -> Option<Vec<u8>> {
    if !h.len().is_multiple_of(2) || h.len() / 2 > MAX_ARCHIVE {
        return None;
    }
    h.as_bytes()
        .chunks(2)
        .map(|c| {
            let hi = char::from(*c.first()?).to_digit(16)?;
            let lo = char::from(*c.get(1)?).to_digit(16)?;
            u8::try_from(hi * 16 + lo).ok()
        })
        .collect()
}

/// A big-endian number of `n` (1 to 8) bytes at `at`.
fn be(data: &[u8], at: usize, n: usize) -> Option<usize> {
    if n == 0 || n > 8 {
        return None;
    }
    let bytes = data.get(at..at.checked_add(n)?)?;
    let v = bytes.iter().fold(0u64, |acc, b| (acc << 8) | u64::from(*b));
    usize::try_from(v).ok()
}

/// A binary property list, as far as an archived string needs it. Written from Apple's
/// published description of the format. Every position is checked before it is read, and no
/// object is read past the offset table.
struct Plist<'a> {
    data: &'a [u8],
    /// Where the 32 bytes of the trailer begin: nothing an object holds lies there or after.
    trailer: usize,
    offset_size: usize,
    ref_size: usize,
    count: usize,
    table: usize,
}

/// Most objects, entries of an array, or pairs of a dictionary looked at.
const MOST_OBJECTS: usize = 10_000;
/// Longest string read, in characters.
const MOST_CHARS: usize = 4096;

impl Plist<'_> {
    /// Where object `index` begins.
    fn object(&self, index: usize) -> Option<usize> {
        if index >= self.count {
            return None;
        }
        let at = self.table.checked_add(index.checked_mul(self.offset_size)?)?;
        if at.checked_add(self.offset_size)? > self.trailer {
            return None;
        }
        let offset = be(self.data, at, self.offset_size)?;
        (offset < self.table).then_some(offset)
    }

    /// The object at `offset`: its kind (the marker's high half), its length or count (for a
    /// UID: its width less one), and where what follows the marker begins.
    fn head(&self, offset: usize) -> Option<(u8, usize, usize)> {
        let marker = *self.data.get(offset)?;
        let (kind, low) = (marker >> 4, usize::from(marker & 0x0f));
        let after = offset.checked_add(1)?;
        if kind == 0x8 || low != 0x0f {
            return Some((kind, low, after));
        }
        // A length of 15 or more follows as an integer object: `0x1n` and 2^n bytes, n ≤ 3.
        let int = *self.data.get(after)?;
        if int >> 4 != 0x1 || int & 0x0f > 3 {
            return None;
        }
        let width = 1usize << (int & 0x0f);
        let start = after.checked_add(1)?;
        Some((kind, be(self.data, start, width)?, start.checked_add(width)?))
    }

    /// The `i`th object reference of a list of them beginning at `start`.
    fn reference(&self, start: usize, i: usize) -> Option<usize> {
        let at = start.checked_add(i.checked_mul(self.ref_size)?)?;
        if at.checked_add(self.ref_size)? > self.table {
            return None;
        }
        be(self.data, at, self.ref_size)
    }

    /// The string object at `offset` (ASCII or UTF-16).
    fn text(&self, offset: usize) -> Option<String> {
        let (kind, n, start) = self.head(offset)?;
        let bytes = |len: usize| {
            let end = start.checked_add(len)?;
            if end > self.table {
                return None;
            }
            self.data.get(start..end)
        };
        match kind {
            0x5 if n <= MOST_CHARS => Some(String::from_utf8_lossy(bytes(n)?).into_owned()),
            0x6 if n <= MOST_CHARS => {
                let units: Vec<u16> = bytes(n.checked_mul(2)?)?.as_chunks::<2>().0.iter().map(|pair| u16::from_be_bytes(*pair)).collect();
                Some(String::from_utf16_lossy(&units))
            }
            _ => None,
        }
    }

    /// A dictionary's value, as an object number, for a string key: its keys come first, then
    /// its values.
    fn lookup(&self, offset: usize, wanted: &str) -> Option<usize> {
        let (kind, n, start) = self.head(offset)?;
        if kind != 0xd || n > MOST_OBJECTS {
            return None;
        }
        for i in 0..n {
            let key = self.reference(start, i)?;
            if self.text(self.object(key)?).as_deref() == Some(wanted) {
                return self.reference(start, n.checked_add(i)?);
            }
        }
        None
    }
}

/// The string a value archived by the system (`NSKeyedArchiver`, a binary property list) holds:
/// the root of `$top` points into `$objects`. Bounded, and only ever reads: anything unexpected
/// is `None`.
pub fn archived_text(data: &[u8]) -> Option<String> {
    if data.len() > MAX_ARCHIVE || data.len() < 8 + 32 || !data.starts_with(b"bplist00") {
        return None;
    }
    let trailer = data.len().checked_sub(32)?;
    let offset_size = usize::from(*data.get(trailer.checked_add(6)?)?);
    let ref_size = usize::from(*data.get(trailer.checked_add(7)?)?);
    let count = be(data, trailer.checked_add(8)?, 8)?;
    let top = be(data, trailer.checked_add(16)?, 8)?;
    let table = be(data, trailer.checked_add(24)?, 8)?;
    if !(1..=8).contains(&offset_size) || !(1..=8).contains(&ref_size) {
        return None;
    }
    if count == 0 || count > MOST_OBJECTS || top >= count || table < 8 || table >= trailer {
        return None;
    }
    let p = Plist { data, trailer, offset_size, ref_size, count, table };
    let top_dict = p.object(top)?;
    let top_value = p.object(p.lookup(top_dict, "$top")?)?;
    let root = p.object(p.lookup(top_value, "root")?)?;
    // The root is a UID: the number of an object in `$objects`.
    let (kind, n, start) = p.head(root)?;
    if kind != 0x8 {
        return None;
    }
    let uid = be(data, start, n.checked_add(1)?)?;
    let objects = p.object(p.lookup(top_dict, "$objects")?)?;
    let (kind, n, start) = p.head(objects)?;
    if kind != 0xa || n > MOST_OBJECTS || uid >= n {
        return None;
    }
    p.text(p.object(p.reference(start, uid)?)?)
}

/// The accounts in what `sqlite3 -json` printed for [`QUERY`]: an array of
/// `{"type", "description", "username", "mail", "identity"}`. Rows of other kinds, or that are
/// no object, are left out; a document that isn't an array fails.
pub fn parse_rows(json_text: &str) -> Reading {
    // An empty result prints nothing at all.
    if json_text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let rows: Value = serde_json::from_str(json_text).map_err(|_| ReadError::Failed)?;
    let rows = rows.as_array().ok_or(ReadError::Failed)?;
    let mut out = Vec::new();
    for row in rows {
        if out.len() >= MOST {
            break;
        }
        let raw = |k: &str| row.get(k).and_then(Value::as_str).unwrap_or_default();
        let Some(kind) = kind_of(raw("type")) else { continue };
        let username = tidy(raw("username"));
        // An IMAP account's user name is often no address: the system keeps the address apart,
        // in a property archived as a binary plist (`identity`, hex).
        let identity = || unhex(raw("identity")).and_then(|bytes| archived_text(&bytes)).and_then(|s| address_of(&s));
        let email = address_of(raw("username")).or_else(identity);
        let mut name = tidy(raw("description"));
        if name.is_empty() {
            name = email.clone().unwrap_or_else(|| username.clone());
        }
        let mail_on = row.get("mail").is_some_and(|m| m.as_i64() == Some(1) || m.as_bool() == Some(true));
        out.push(Found { kind, name, username, email, mail_on });
    }
    Ok(out)
}

/// The query run against the system's account database. Texts are cut and archived addresses
/// left out past a size in the query already, so that no row can make the answer too long. Mail
/// is on when the account's enabled data classes hold `com.apple.Dataclass.Mail`, whose name the
/// system keeps archived: its 24 characters follow the marker of an ASCII string of 15 or more
/// (`5F 10 18`), which no longer name begins with.
#[cfg(target_os = "macos")]
const QUERY: &str = "select t.ZIDENTIFIER as type, substr(a.ZACCOUNTDESCRIPTION, 1, 500) as description, \
     substr(a.ZUSERNAME, 1, 500) as username, \
     exists(select 1 from Z_2ENABLEDDATACLASSES e join ZDATACLASS d on d.Z_PK = e.Z_7ENABLEDDATACLASSES \
       where e.Z_2ENABLEDACCOUNTS = a.Z_PK and instr(d.ZNAME, X'5F1018' || cast('com.apple.Dataclass.Mail' as blob)) > 0) as mail, \
     (select hex(p.ZVALUE) from ZACCOUNTPROPERTY p where p.ZOWNER = a.Z_PK and p.ZKEY = 'IdentityEmailAddress' \
       and length(p.ZVALUE) <= 4096 limit 1) as identity \
     from ZACCOUNT a join ZACCOUNTTYPE t on a.ZACCOUNTTYPE = t.Z_PK \
     where t.ZIDENTIFIER in ('com.apple.account.Google', 'com.apple.account.Exchange', 'com.apple.account.IMAP', \
       'com.apple.account.Yahoo', 'com.apple.account.Hotmail', 'com.apple.account.aol') \
     and a.ZPARENTACCOUNT is null order by a.Z_PK limit 200";

/// The system's mail accounts. Runs on a worker, never the UI thread.
#[cfg(target_os = "macos")]
pub fn read() -> Reading {
    use std::io::{ErrorKind, Read as _};
    use std::process::{Command, Stdio};

    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).filter(|h| h.is_absolute()).ok_or(ReadError::Failed)?;
    let db = home.join("Library/Accounts/Accounts4.sqlite");
    // macOS keeps the folder behind Full Disk Access: a refusal says so, before `sqlite3` runs.
    match std::fs::symlink_metadata(&db) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err(ReadError::Failed),
        // A Mac that never had an Internet Account has no database: no accounts.
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) if e.kind() == ErrorKind::PermissionDenied => return Err(ReadError::NoAccess),
        Err(_) => return Err(ReadError::Failed),
    }
    match std::fs::File::open(&db) {
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::PermissionDenied => return Err(ReadError::NoAccess),
        Err(_) => return Err(ReadError::Failed),
    }
    // Read-only, safe mode (no files attached, no programs run), no `~/.sqliterc`, and the path
    // after `--`, absolute: never taken for an option or a `file:` address.
    let mut child = Command::new("/usr/bin/sqlite3")
        .args(["-readonly", "-batch", "-safe", "-init", "/dev/null", "-cmd", ".timeout 2000", "-json", "--"])
        .arg(&db)
        .arg(QUERY)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| ReadError::Failed)?;
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(ReadError::Failed);
    };
    let reader = std::thread::Builder::new().name("apple mail accounts output".into()).spawn(move || {
        let mut buf = Vec::new();
        let read = (&mut stdout).take(u64::try_from(MAX_OUT).unwrap_or(u64::MAX).saturating_add(1)).read_to_end(&mut buf);
        read.map(|_| buf)
    });
    let Ok(reader) = reader else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(ReadError::Failed);
    };
    let fail = |mut child: std::process::Child| {
        let _ = child.kill();
        let _ = child.wait();
        Err(ReadError::Failed)
    };
    let (mut reader, mut out) = (Some(reader), None);
    let started = std::time::Instant::now();
    let status = loop {
        // All it printed, once it stopped printing; more than it may print, and it is stopped.
        if reader.as_ref().is_some_and(std::thread::JoinHandle::is_finished) {
            match reader.take().map(std::thread::JoinHandle::join) {
                Some(Ok(Ok(bytes))) if bytes.len() <= MAX_OUT => out = Some(bytes),
                _ => return fail(child),
            }
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < TIME => std::thread::sleep(std::time::Duration::from_millis(20)),
            _ => return fail(child),
        }
    };
    // It has ended, so its output has: the reader finishes now if it hadn't.
    if let Some(reader) = reader {
        match reader.join() {
            Ok(Ok(bytes)) if bytes.len() <= MAX_OUT => out = Some(bytes),
            _ => return Err(ReadError::Failed),
        }
    }
    let Some(out) = out else { return Err(ReadError::Failed) };
    if !status.success() {
        return Err(ReadError::Failed);
    }
    parse_rows(&String::from_utf8_lossy(&out))
}
