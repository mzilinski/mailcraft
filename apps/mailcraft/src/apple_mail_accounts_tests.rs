// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Accounts from Apple Mail: what the system's list comes to, with made-up accounts only, and
//! the reader of archived values against real archives and hostile ones. (The tests never read
//! the accounts of whoever runs them.)

use mailcraft_ui_egui::apple_mail_accounts::{MOST, ReadError};
use serde_json::json;

use crate::apple_mail_accounts::{archived_text, parse_rows};

/// `NSKeyedArchiver.archivedData(withRootObject:requiringSecureCoding:)` of three strings, made
/// by macOS: ASCII under 15 characters, UTF-16 with umlauts, and ASCII of 52 characters (a
/// length of its own after the marker).
const SHORT: &str = "62706c6973743030d4010203040506070a582476657273696f6e592461726368697665725424746f7058246f626a6563747312000186a05f100f4e534b657965644172636869766572d1080954726f6f748001a20b0c55246e756c6c5f100f616461406578616d706c652e6f726708111a24293237494c5153565c0000000000000101000000000000000d0000000000000000000000000000006e";
const UTF16: &str = "62706c6973743030d4010203040506070a582476657273696f6e592461726368697665725424746f7058246f626a6563747312000186a05f100f4e534b657965644172636869766572d1080954726f6f748001a20b0c55246e756c6c6f1019006a00fc007200670065006e002e006d00fc006c006c006500720040006500780061006d0070006c0065002e006f0072006708111a24293237494c5153565c0000000000000101000000000000000d00000000000000000000000000000091";
const LONG: &str = "62706c6973743030d4010203040506070a582476657273696f6e592461726368697665725424746f7058246f626a6563747312000186a05f100f4e534b657965644172636869766572d1080954726f6f748001a20b0c55246e756c6c5f103461616161616161616161616161616161616161616161616161616161616161616161616161616161406578616d706c652e6f726708111a24293237494c5153565c0000000000000101000000000000000d00000000000000000000000000000093";

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
}

fn row(kind: &str, description: &str, username: &str, mail: i64) -> serde_json::Value {
    json!({"type": kind, "description": description, "username": username, "mail": mail, "identity": null})
}

#[test]
fn reads_what_macos_archives() {
    assert_eq!(archived_text(&bytes(SHORT)).as_deref(), Some("ada@example.org"));
    assert_eq!(archived_text(&bytes(UTF16)).as_deref(), Some("jürgen.müller@example.org"));
    assert_eq!(archived_text(&bytes(LONG)), Some(format!("{}@example.org", "a".repeat(40))));
}

#[test]
fn takes_mail_accounts_and_nothing_else() {
    let rows = json!([
        row("com.apple.account.Google", "Google", "ada@example.org", 1),
        row("com.apple.account.Exchange", "Work", "bo@example.com", 0),
        row("com.apple.account.IMAP", "School", "cy", 1),
        row("com.apple.account.Yahoo", "Y", "dee@example.net", 1),
        row("com.apple.account.Hotmail", "O", "eve@example.net", 1),
        row("com.apple.account.aol", "A", "fay@example.net", 1),
        row("com.apple.account.CalDAV", "Cal", "cy@example.org", 1),
        row("com.apple.account.AppleAccount", "iCloud", "gus@example.org", 1),
        42
    ]);
    let found = parse_rows(&rows.to_string()).unwrap();
    let kinds: Vec<_> = found.iter().map(|f| f.kind).collect();
    assert_eq!(kinds, ["google", "exchange", "imap", "yahoo", "outlook", "aol"]);
    assert_eq!(found[0].email.as_deref(), Some("ada@example.org"));
    assert!(found[0].mail_on && !found[1].mail_on);
    // A bare user name is not offered as an address.
    assert_eq!(found[2].email, None);
    assert_eq!(found[2].username, "cy");
}

#[test]
fn an_imap_accounts_address_comes_from_its_archived_property() {
    let mut r = row("com.apple.account.IMAP", "School", "cy", 1);
    r["identity"] = json!(UTF16);
    let found = parse_rows(&json!([r]).to_string()).unwrap();
    assert_eq!(found[0].email.as_deref(), Some("jürgen.müller@example.org"));
    let mut r = row("com.apple.account.IMAP", "School", "cy", 1);
    r["identity"] = json!(SHORT);
    let found = parse_rows(&json!([r]).to_string()).unwrap();
    assert_eq!(found[0].email.as_deref(), Some("ada@example.org"));
    // Damaged or not hex: no address, and still the account.
    for bad in ["zz", "abc", "", &SHORT[..SHORT.len() - 2]] {
        let mut r = row("com.apple.account.IMAP", "School", "cy", 1);
        r["identity"] = json!(bad);
        let found = parse_rows(&json!([r]).to_string()).unwrap();
        assert_eq!((found.len(), found[0].email.as_deref()), (1, None), "{bad}");
    }
}

#[test]
fn only_an_address_the_wizard_takes_is_offered_and_never_a_cut_one() {
    let long = format!("{}@example.com", "a".repeat(190));
    let too_long = format!("{}@example.com", "a".repeat(250));
    for (username, offered) in [
        ("a@b..com", false),
        ("a@bücher.de", false),
        ("a@b@example.org", false),
        ("a b@example.org", false),
        (&format!("a@{}.org", "x".repeat(64)), false),
        (&too_long, false),
        (&long, true),
        ("  ada@example.org ", true),
    ] {
        let found = parse_rows(&json!([row("com.apple.account.IMAP", "", username, 1)]).to_string()).unwrap();
        assert_eq!(found[0].email.is_some(), offered, "{username}");
        if offered {
            // Whole: the shown name is cut at 200 characters, the address never.
            assert_eq!(found[0].email.as_deref(), Some(username.trim()));
        }
    }
}

#[test]
fn text_from_the_system_is_made_harmless() {
    let rows = json!([{"type": "com.apple.account.IMAP", "description": "a\nb\u{0}c", "username": "x@y\n.example", "mail": 1}]).to_string();
    let found = parse_rows(&rows).unwrap();
    assert_eq!(found[0].name, "a b c");
    assert_eq!(found[0].email, None);
    let long = json!([row("com.apple.account.IMAP", &"é".repeat(1000), "u", 1)]).to_string();
    assert_eq!(parse_rows(&long).unwrap()[0].name.chars().count(), 200);
}

#[test]
fn an_account_without_a_name_is_shown_by_its_address_or_user_name() {
    let found =
        parse_rows(&json!([row("com.apple.account.Google", "", "ada@example.org", 1), row("com.apple.account.IMAP", " ", "cy", 1)]).to_string())
            .unwrap();
    assert_eq!(found[0].name, "ada@example.org");
    assert_eq!(found[1].name, "cy");
}

#[test]
fn mail_is_on_only_when_the_system_says_so() {
    for (mail, on) in [(json!(1), true), (json!(true), true), (json!(0), false), (json!(false), false), (json!("1"), false), (json!(null), false)] {
        let r = json!([{"type": "com.apple.account.IMAP", "description": "d", "username": "u", "mail": mail}]);
        assert_eq!(parse_rows(&r.to_string()).unwrap()[0].mail_on, on, "{mail}");
    }
}

#[test]
fn hostile_documents_fail_or_are_empty() {
    assert_eq!(parse_rows(""), Ok(Vec::new()));
    assert_eq!(parse_rows(" \n"), Ok(Vec::new()));
    assert_eq!(parse_rows("[]"), Ok(Vec::new()));
    for bad in ["{", "null", "{\"a\":1}", "\"x\"", "[[[[", "[{\"type\":"] {
        assert_eq!(parse_rows(bad), Err(ReadError::Failed), "{bad}");
    }
    let many: Vec<_> = (0..MOST + 50).map(|i| row("com.apple.account.IMAP", &i.to_string(), "u", 1)).collect();
    assert_eq!(parse_rows(&json!(many).to_string()).unwrap().len(), MOST);
}

/// A binary property list made by hand from its objects, each already written with its
/// references (`ref_size` bytes), and offsets of `offset_size` bytes.
fn plist(objects: &[Vec<u8>], offset_size: u8, ref_size: u8) -> Vec<u8> {
    let mut out = b"bplist00".to_vec();
    let mut offsets = Vec::new();
    for o in objects {
        offsets.push(out.len());
        out.extend(o);
    }
    let table = out.len();
    for at in offsets {
        out.extend(&(at as u64).to_be_bytes()[8 - usize::from(offset_size.clamp(1, 8))..]);
    }
    out.extend([0, 0, 0, 0, 0, 0, offset_size, ref_size]);
    out.extend((objects.len() as u64).to_be_bytes());
    out.extend(0u64.to_be_bytes());
    out.extend((table as u64).to_be_bytes());
    out
}

/// An ASCII string object; from 15 characters its length follows the marker (`0x10`, one byte).
fn ascii(t: &str) -> Vec<u8> {
    let mut v = if t.len() < 15 { vec![0x50 | t.len() as u8] } else { vec![0x5f, 0x10, t.len() as u8] };
    v.extend(t.as_bytes());
    v
}

/// The archive of `text` the way `NSKeyedArchiver` lays it out, with `objects` and `uid` as
/// given (both already written): 0 dict{$top, $objects}, 1 dict{root}, 2 the objects, 3 "$top",
/// 4 "$objects", 5 "root", 6 the UID, 7 "$null", 8 the text.
fn archive(objects: Vec<u8>, uid: Vec<u8>, ref_size: u8) -> Vec<u8> {
    let r = |n: usize| (n as u64).to_be_bytes()[8 - usize::from(ref_size)..].to_vec();
    let dict = |pairs: &[(usize, usize)]| {
        let mut v = vec![0xd0 | pairs.len() as u8];
        pairs.iter().for_each(|(k, _)| v.extend(r(*k)));
        pairs.iter().for_each(|(_, val)| v.extend(r(*val)));
        v
    };
    plist(
        &[
            dict(&[(3, 1), (4, 2)]),
            dict(&[(5, 6)]),
            objects,
            ascii("$top"),
            ascii("$objects"),
            ascii("root"),
            uid,
            ascii("$null"),
            ascii("ada@example.org"),
        ],
        1,
        ref_size,
    )
}

#[test]
fn a_hand_made_archive_reads_and_its_parts_are_checked() {
    let fine = archive(vec![0xa2, 7, 8], vec![0x80, 1], 1);
    assert_eq!(archived_text(&fine).as_deref(), Some("ada@example.org"));
    // A UID past the objects, or of 9 to 16 bytes: nothing.
    assert_eq!(archived_text(&archive(vec![0xa2, 7, 8], vec![0x80, 2], 1)), None);
    for width in 8..16u8 {
        let mut uid = vec![0x80 | width];
        uid.extend(vec![0; usize::from(width) + 1]);
        assert_eq!(archived_text(&archive(vec![0xa2, 7, 8], uid, 1)), None, "{width}");
    }
    // Offsets or references of no size, or of more than 8 bytes.
    let trailer = fine.len() - 32;
    for (at, value) in [(6, 0), (7, 0), (6, 9), (7, 9), (6, 255), (7, 255)] {
        let mut bad = fine.clone();
        bad[trailer + at] = value;
        assert_eq!(archived_text(&bad), None, "trailer byte {at} = {value}");
    }
}

/// The review's case: an array of `$objects` that says it holds 2^64−1 entries and a UID of 8
/// bytes near the top of the range used to overflow `start + uid * ref_size` (a panic in a
/// debug build, another object read in a release build).
#[test]
fn a_huge_uid_or_array_never_overflows() {
    for ref_size in [1u8, 2] {
        for uid in [0x8000_0000_0000_0000u64, u64::MAX - 1, u64::MAX] {
            let mut objects = vec![0xaf, 0x13];
            objects.extend(u64::MAX.to_be_bytes());
            let mut u = vec![0x87];
            u.extend(uid.to_be_bytes());
            assert_eq!(archived_text(&archive(objects, u, ref_size)), None, "{ref_size} {uid:#x}");
        }
        // An array as long as the objects say, and a UID inside it but past what the file holds.
        let mut objects = vec![0xaf, 0x10, 200];
        objects.extend([7, 8]);
        let u = vec![0x80, 150];
        assert_eq!(archived_text(&archive(objects, u, ref_size)), None);
    }
}

#[test]
fn every_damage_to_a_real_archive_is_nothing_or_a_short_string() {
    for hex in [SHORT, UTF16, LONG] {
        let whole = bytes(hex);
        for n in 0..whole.len() {
            assert_eq!(archived_text(&whole[..n]), None, "cut at {n}");
        }
        for at in 0..whole.len() {
            for value in [0x00, 0xff, whole[at] ^ 0x01, whole[at] ^ 0x80, 0x0f, 0x10, 0x5f, 0x8f, 0xaf, 0xdf] {
                let mut bad = whole.clone();
                bad[at] = value;
                if let Some(text) = archived_text(&bad) {
                    assert!(text.chars().count() <= 4096, "{at} = {value:#x}");
                }
            }
        }
    }
    assert_eq!(archived_text(&vec![0; 70_000]), None);
}
