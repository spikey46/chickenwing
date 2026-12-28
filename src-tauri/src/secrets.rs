// ChickenWing - saved login passwords in the OS keyring (Secret Service on Linux).
// The password never goes to the web view: the UI can only set or delete it.
// SPDX-License-Identifier: GPL-3.0-or-later

const SERVICE: &str = "chickenwing";

fn entry(login_id: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, login_id).map_err(|e| e.to_string())
}

pub fn set(login_id: &str, password: &str) -> Result<(), String> {
    entry(login_id)?.set_password(password).map_err(|e| e.to_string())
}

pub fn get(login_id: &str) -> Option<String> {
    entry(login_id).ok()?.get_password().ok()
}

const PART: usize = 1000; // the Windows Credential Manager holds 1280 characters per entry

/// A longer text, in as many entries as it takes; the first line of the first says how many.
pub fn set_long(id: &str, text: &str) -> Result<(), String> {
    let old = parts(id);
    let list = split(text);
    for (i, p) in list.iter().enumerate().rev() { set(&part_id(id, i), p)?; }
    for i in list.len()..old { delete(&part_id(id, i))?; }
    Ok(())
}

pub fn get_long(id: &str) -> Option<String> {
    let first = get(id)?;
    let Some((n, rest)) = count(&first) else { return Some(first) };
    let mut out = rest.to_string();
    for i in 1..n { out += &get(&part_id(id, i))?; }
    Some(out)
}

pub fn delete_long(id: &str) -> Result<(), String> {
    for i in (0..parts(id).max(1)).rev() { delete(&part_id(id, i))?; }
    Ok(())
}

fn part_id(id: &str, i: usize) -> String { if i == 0 { id.into() } else { format!("{id}-part{i}") } }
fn parts(id: &str) -> usize { get(id).map_or(0, |f| count(&f).map_or(1, |(n, _)| n)) }
fn count(first: &str) -> Option<(usize, &str)> {
    let (n, rest) = first.strip_prefix("#parts=")?.split_once('\n')?;
    Some((n.parse().ok().filter(|n| *n <= 100)?, rest))
}
fn split(text: &str) -> Vec<String> {
    if text.len() <= PART { return vec![text.into()]; }
    let chars: Vec<char> = text.chars().collect();
    let mut list: Vec<String> = chars.chunks(PART).map(|c| c.iter().collect()).collect();
    list[0] = format!("#parts={}\n{}", list.len(), list[0]);
    list
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_long_text_is_split_and_a_short_one_is_as_before() {
        assert_eq!(super::split("[Interface]\n"), ["[Interface]\n"]);
        let text = "0123456789".repeat(250);
        let p = super::split(&text);
        assert!(p.len() == 3 && p.iter().all(|x| x.len() < 1280));
        let (n, first) = super::count(&p[0]).unwrap();
        assert_eq!((n, format!("{first}{}{}", p[1], p[2])), (3, text));
        assert_eq!(super::count("[Interface]\nx"), None);
    }
}

pub fn delete(login_id: &str) -> Result<(), String> {
    match entry(login_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}
