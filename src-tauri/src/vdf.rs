// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
#[derive(Debug, PartialEq)]
pub enum Value {
    Str(String),
    Obj(Vec<(String, Value)>),
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries()
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v)
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            Value::Obj(_) => None,
        }
    }

    pub fn entries(&self) -> &[(String, Value)] {
        match self {
            Value::Obj(entries) => entries,
            Value::Str(_) => &[],
        }
    }
}

pub fn parse(text: &str) -> Result<Value, String> {
    let mut tokens = Tokens {
        chars: text.chars().peekable(),
    };
    let entries = block(&mut tokens, false)?;
    Ok(Value::Obj(entries))
}

enum Token {
    Open,
    Close,
    Text(String),
}

struct Tokens<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
}

impl Tokens<'_> {
    fn next(&mut self) -> Result<Option<Token>, String> {
        loop {
            match self.chars.peek() {
                None => return Ok(None),
                Some(c) if c.is_whitespace() => {
                    self.chars.next();
                }
                Some('/') => {
                    self.chars.next();
                    if self.chars.next() != Some('/') {
                        return Err("vdf: a single '/'".into());
                    }
                    while self.chars.next_if(|&c| c != '\n').is_some() {}
                }
                Some('{') => {
                    self.chars.next();
                    return Ok(Some(Token::Open));
                }
                Some('}') => {
                    self.chars.next();
                    return Ok(Some(Token::Close));
                }
                Some('"') => {
                    self.chars.next();
                    let mut text = String::new();
                    loop {
                        match self.chars.next() {
                            None => return Err("vdf: unterminated string".into()),
                            Some('"') => break,
                            Some('\\') => match self.chars.next() {
                                Some('n') => text.push('\n'),
                                Some('t') => text.push('\t'),
                                Some(c) => text.push(c),
                                None => return Err("vdf: unterminated string".into()),
                            },
                            Some(c) => text.push(c),
                        }
                    }
                    return Ok(Some(Token::Text(text)));
                }
                Some(_) => {
                    let mut text = String::new();
                    while let Some(c) = self.chars.next_if(|c| !c.is_whitespace() && !"{}\"".contains(*c)) {
                        text.push(c);
                    }
                    return Ok(Some(Token::Text(text)));
                }
            }
        }
    }
}

fn block(tokens: &mut Tokens, nested: bool) -> Result<Vec<(String, Value)>, String> {
    let mut entries = Vec::new();
    loop {
        let key = match tokens.next()? {
            Some(Token::Text(key)) => key,
            Some(Token::Close) if nested => return Ok(entries),
            None if !nested => return Ok(entries),
            _ => return Err("vdf: expected a key".into()),
        };
        let value = match tokens.next()? {
            Some(Token::Text(value)) => Value::Str(value),
            Some(Token::Open) => Value::Obj(block(tokens, true)?),
            _ => return Err(format!("vdf: no value for {key:?}")),
        };
        entries.push((key, value));
    }
}

#[cfg(not(windows))]
pub fn shortcuts(data: &[u8]) -> Vec<(u32, String)> {
    let mut found = Vec::new();
    let mut at = 1;
    if data.first() != Some(&0) || cstr(data, &mut at).is_none() {
        return found;
    }
    while data.get(at) == Some(&0) {
        at += 1;
        if cstr(data, &mut at).is_none() {
            break;
        }
        let (mut appid, mut name) = (None, None);
        loop {
            let Some(&kind) = data.get(at) else { return found };
            at += 1;
            if kind == 0x08 {
                break;
            }
            let Some(key) = cstr(data, &mut at) else { return found };
            match kind {
                0x01 => {
                    let Some(value) = cstr(data, &mut at) else { return found };
                    if key.eq_ignore_ascii_case("appname") {
                        name = Some(value);
                    }
                }
                0x02 => {
                    let Some(bytes) = data.get(at..at + 4) else {
                        return found;
                    };
                    at += 4;
                    if key.eq_ignore_ascii_case("appid") {
                        appid = Some(u32::from_le_bytes(bytes.try_into().unwrap_or_default()));
                    }
                }
                0x00 => {
                    if !skip_block(data, &mut at) {
                        return found;
                    }
                }
                _ => return found,
            }
        }
        if let (Some(appid), Some(name)) = (appid, name) {
            found.push((appid, name));
        }
    }
    found
}

#[cfg(not(windows))]
fn cstr(data: &[u8], at: &mut usize) -> Option<String> {
    let len = data.get(*at..)?.iter().position(|&b| b == 0)?;
    let text = String::from_utf8_lossy(&data[*at..*at + len]).into_owned();
    *at += len + 1;
    Some(text)
}

#[cfg(not(windows))]
fn skip_block(data: &[u8], at: &mut usize) -> bool {
    let mut depth = 1;
    while depth > 0 {
        let Some(&kind) = data.get(*at) else { return false };
        *at += 1;
        if kind == 0x08 {
            depth -= 1;
            continue;
        }
        if cstr(data, at).is_none() {
            return false;
        }
        let ok = match kind {
            0x00 => {
                depth += 1;
                true
            }
            0x01 => cstr(data, at).is_some(),
            0x02 => {
                *at += 4;
                *at <= data.len()
            }
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    #[test]
    fn steam_shortcuts() {
        let mut data = b"\x00shortcuts\x00".to_vec();
        let shortcut = |index: &str, appid: u32, name: &str, tags: bool| {
            let mut s = format!("\x00{index}\x00").into_bytes();
            s.extend(b"\x02appid\x00");
            s.extend(appid.to_le_bytes());
            s.extend(format!("\x01AppName\x00{name}\x00\x01Exe\x00\"C:\\EA\\EADesktop.exe\"\x00").as_bytes());
            if tags {
                s.extend(b"\x00tags\x00\x010\x00Mods\x00\x08");
            }
            s.extend(b"\x02LastPlayTime\x00\x01\x02\x03\x04\x08");
            s
        };
        data.extend(shortcut("0", 3_228_036_219, "EA app", true));
        let first = data.len();
        data.extend(shortcut("1", 2_900_000_001, "Bottles", false));
        data.extend(b"\x08\x08");
        assert_eq!(
            shortcuts(&data),
            [
                (3_228_036_219, "EA app".to_string()),
                (2_900_000_001, "Bottles".to_string())
            ]
        );
        assert_eq!(shortcuts(&data[..first + 9]), [(3_228_036_219, "EA app".to_string())]);
        assert!(shortcuts(b"").is_empty());
        assert!(shortcuts(b"\x01x\x00").is_empty());
        let zeros = vec![0u8; 4 << 20];
        let found = std::thread::Builder::new()
            .stack_size(64 << 10)
            .spawn(move || shortcuts(&zeros))
            .unwrap()
            .join()
            .unwrap();
        assert!(found.is_empty());
    }

    #[test]
    fn steam_library_folders() {
        let text = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"   // Windows paths come escaped
		"apps" { "228980" "362681189" }
	}
	"1" { "path" "/data/SteamLibrary" }
}"#;
        let vdf = parse(text).unwrap();
        let folders = vdf.get("LibraryFolders").unwrap();
        let paths: Vec<&str> = folders
            .entries()
            .iter()
            .filter_map(|(_, f)| f.get("path")?.as_str())
            .collect();
        assert_eq!(paths, [r"C:\Program Files (x86)\Steam", "/data/SteamLibrary"]);
        assert_eq!(
            folders
                .get("0")
                .unwrap()
                .get("apps")
                .unwrap()
                .get("228980")
                .unwrap()
                .as_str(),
            Some("362681189")
        );
    }

    #[test]
    fn broken_files_are_errors() {
        assert!(parse(r#""a" { "b" "c" "#).is_err());
        assert!(parse(r#""a" "b" }"#).is_err());
        assert!(parse(r#""a"#).is_err());
    }
}
