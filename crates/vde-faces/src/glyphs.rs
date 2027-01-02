use crate::scripts::Codepoints;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Letter {
    pub ch: char,
    pub code: u32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub name: &'static str,
    pub start: u32,
    pub end: u32,
    pub letters: Vec<Letter>,
}

pub fn letter_name(ch: char) -> String {
    unicode_names2::name(ch)
        .map(|name| name.to_string())
        .unwrap_or_else(|| format!("U+{:04X}", ch as u32))
}

pub fn letters_by_block(codepoints: &Codepoints) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();

    for ch in codepoints.iter() {
        let code = ch as u32;
        let (block_name, start, end) = unicode_blocks::find_unicode_block(ch)
            .map(|block| (block.name(), block.start(), block.end()))
            .unwrap_or(("Other", code, code));
        let letter = Letter {
            ch,
            code,
            name: letter_name(ch),
        };

        if let Some(last) = blocks.last_mut()
            && last.start == start
            && last.end == end
            && last.name == block_name
        {
            last.letters.push(letter);
        } else {
            blocks.push(Block {
                name: block_name,
                start,
                end,
                letters: vec![letter],
            });
        }
    }

    blocks
}

pub fn search_letters(codepoints: &Codepoints, query: &str) -> Vec<Letter> {
    let trimmed = query.trim();

    if trimmed.is_empty() {
        return codepoints
            .iter()
            .map(|ch| Letter {
                ch,
                code: ch as u32,
                name: letter_name(ch),
            })
            .collect();
    }

    let mut matches: Vec<Letter> = Vec::new();

    if let Some(single) = single_char(trimmed)
        && codepoints.contains(single)
    {
        matches.push(Letter {
            ch: single,
            code: single as u32,
            name: letter_name(single),
        });
    }

    if let Some(target_cp) = parse_codepoint_query(trimmed)
        && let Some(ch) = char::from_u32(target_cp)
        && codepoints.contains(ch)
        && !matches.iter().any(|letter| letter.ch == ch)
    {
        matches.push(Letter {
            ch,
            code: target_cp,
            name: letter_name(ch),
        });
    }

    let needle_words: Vec<String> = trimmed
        .split_whitespace()
        .map(str::to_ascii_uppercase)
        .collect();

    if !needle_words.is_empty() {
        for ch in codepoints.iter() {
            if matches.iter().any(|letter| letter.ch == ch) {
                continue;
            }

            let Some(name_iter) = unicode_names2::name(ch) else {
                continue;
            };
            let name = name_iter.to_string();

            if needle_words.iter().all(|word| name.contains(word.as_str())) {
                matches.push(Letter {
                    ch,
                    code: ch as u32,
                    name,
                });
            }
        }
    }

    matches
}

fn single_char(text: &str) -> Option<char> {
    let mut chars = text.chars();

    let first = chars.next()?;

    chars.next().is_none().then_some(first)
}

fn parse_codepoint_query(query: &str) -> Option<u32> {
    let hex = query
        .strip_prefix("U+")
        .or_else(|| query.strip_prefix("u+"))
        .or_else(|| query.strip_prefix("0x"))
        .or_else(|| query.strip_prefix("0X"))
        .unwrap_or(query);

    if hex.is_empty() || hex.len() > 6 || !hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return None;
    }

    u32::from_str_radix(hex, 16)
        .ok()
        .filter(|cp| char::from_u32(*cp).is_some())
}
