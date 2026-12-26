//! The folder where the browser keeps what sites want to find again. It belongs to the
//! user, and nobody else can look into it.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use uno::abi::rights;
use uno::{files, users};

/// How long changes wait, so that many of them get written together. In milliseconds.
pub const DELAY: u64 = 3000;
/// Larger files are not ours.
const MOST: u64 = 32 << 20;
/// One of this many parts of the disk stays free.
const SPARE: u64 = 20;

fn folder() -> String {
    format!("{}/settings/web", users::home().as_str())
}

/// Reads a file, if it is there.
pub fn read(name: &str) -> Option<Vec<u8>> {
    let path = format!("{}/{name}", folder());
    let size = files::describe(&path).ok()?.size;
    if size > MOST {
        return None;
    }
    let mut data = vec![0; size as usize];
    let count = files::read(&path, 0, &mut data).ok()?;
    data.truncate(count);
    Some(data)
}

/// Writes a file, or deletes it if there is nothing to write. If that does not work,
/// everything still works until the browser closes.
pub fn write(name: &str, data: &[u8]) {
    let folder = folder();
    let path = format!("{folder}/{name}");
    if data.is_empty() {
        let _ = files::remove(&path);
        return;
    }
    let has_room = files::space_at(users::home().as_str())
        .is_ok_and(|(total, free)| data.len() as u64 <= free.saturating_sub(total / SPARE));
    if !has_room {
        return;
    }
    // Both usually are there already, and then this fails without harm.
    let _ = files::make_folder(&format!("{}/settings", users::home().as_str()));
    let _ = files::make_folder(&folder);
    // Who has these files is signed in everywhere, so nothing gets written before the
    // folder is closed for others.
    if users::set_rights(&folder, None, rights::PRIVATE).is_ok() {
        let _ = files::write(&path, data);
    }
}

/// The names of all files whose names start like this.
pub fn names(start: &str) -> Vec<String> {
    let folder = folder();
    let files = files::list(&folder).filter_map(Result::ok);
    let names = files.map(|file| String::from(file.name()));
    names.filter(|name| name.starts_with(start)).collect()
}
