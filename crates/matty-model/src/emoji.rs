//! The standard emoji: the Mattermost webapp's own list (`emoji.tsv`, from
//! `scripts/import-emoji.py`), so every name, alias and skin tone the
//! official client sends means the same emoji here.

use std::collections::HashMap;
use std::sync::OnceLock;

/// One emoji, as the webapp lists it.
pub struct Entry {
    /// Its group, such as `food-drink`.
    pub category: &'static str,
    /// Its characters.
    pub glyph: &'static str,
    /// Mattermost's names for it; the first is the one reactions use.
    pub names: Vec<&'static str>,
    /// Its Unicode name, which search also matches.
    pub label: &'static str,
    /// Its five single-tone versions' names, lightest first, or none.
    pub tones: Vec<&'static str>,
}

struct Catalog {
    entries: Vec<Entry>,
    /// Every name, toned ones included, to its glyph.
    glyphs: HashMap<&'static str, &'static str>,
    /// Every glyph, without its variation selectors, to its first name.
    names: HashMap<String, &'static str>,
    /// A toned version's name to the name of its default-tone emoji.
    untoned: HashMap<&'static str, &'static str>,
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| parse(include_str!("emoji.tsv")))
}

fn parse(source: &'static str) -> Catalog {
    let mut catalog = Catalog {
        entries: Vec::new(),
        glyphs: HashMap::new(),
        names: HashMap::new(),
        untoned: HashMap::new(),
    };
    for line in source.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&'static str> = line.split('\t').collect();
        let (glyph, names) = match fields.as_slice() {
            ["E", category, glyph, names, label, tones] => {
                let names: Vec<&'static str> = names.split(' ').collect();
                let tones: Vec<&'static str> = tones.split(' ').filter(|t| !t.is_empty()).collect();
                for tone in &tones {
                    catalog.untoned.insert(tone, names[0]);
                }
                catalog.entries.push(Entry {
                    category,
                    glyph,
                    names: names.clone(),
                    label,
                    tones,
                });
                (*glyph, names)
            }
            ["T", glyph, names] => (*glyph, names.split(' ').collect()),
            _ => continue,
        };
        for name in &names {
            catalog.glyphs.entry(name).or_insert(glyph);
        }
        catalog.names.entry(plain(glyph)).or_insert(names[0]);
    }
    catalog
}

/// `glyph` without variation selectors, which some clients send and
/// others leave out (❤️ and ❤ are the same heart).
fn plain(glyph: &str) -> String {
    glyph
        .chars()
        .filter(|c| *c != '\u{fe0f}' && *c != '\u{fe0e}')
        .collect()
}

/// Every standard emoji, in the order Mattermost shows them.
pub fn entries() -> &'static [Entry] {
    &catalog().entries
}

/// The glyph a Mattermost name stands for, `+1_medium_skin_tone` and
/// aliases such as `thumbsup` included.
pub fn glyph(name: &str) -> Option<&'static str> {
    catalog().glyphs.get(name).copied()
}

/// `text` with each `:shortcode:` it knows replaced by its glyph, as a
/// notification shows a message; unknown names, such as custom emoji, stay.
pub fn with_glyphs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(':') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let name_end = after.find(|c: char| !(c.is_alphanumeric() || "_+-".contains(c)));
        match name_end {
            Some(end) if end > 0 && after[end..].starts_with(':') => match glyph(&after[..end]) {
                Some(found) => {
                    out.push_str(found);
                    rest = &after[end + 1..];
                }
                None => {
                    out.push(':');
                    rest = after;
                }
            },
            _ => {
                out.push(':');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The Mattermost name for a glyph, with its skin tone's suffix when it
/// has one.
pub fn name_of(glyph: &str) -> Option<&'static str> {
    catalog().names.get(&plain(glyph)).copied()
}

/// The name of the default-tone emoji that `name` is a toned version of.
pub fn untoned(name: &str) -> Option<&'static str> {
    catalog().untoned.get(name).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcodes_become_glyphs_and_the_rest_stays() {
        assert_eq!(with_glyphs("ship it :tada: now"), "ship it 🎉 now");
        assert_eq!(with_glyphs(":+1::+1:"), "👍👍");
        assert_eq!(
            with_glyphs("at 10:30: :party_parrot:"),
            "at 10:30: :party_parrot:"
        );
        assert_eq!(with_glyphs("a: b"), "a: b");
        assert_eq!(with_glyphs("ends with :"), "ends with :");
    }
}
