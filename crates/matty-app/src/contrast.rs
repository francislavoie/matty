//! WCAG 2.1 contrast checks for every foreground/background pair Matty
//! draws (#172). The table in `docs/accessibility/contrast.md` is written
//! from [`pairs`]; a test fails when a pair drops below its threshold or
//! when the table is out of date.

use gpui_kit::Rgba;

use crate::style::{Palette, theme};
use crate::ui::theme::{ThemeMode, UiColors};

/// What a pair is: text needs 4.5:1, other UI (focus rings, presence dots,
/// icons that carry meaning) needs 3:1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Ui,
}

impl Kind {
    /// The WCAG AA minimum for this kind.
    pub fn minimum(self) -> f32 {
        match self {
            Kind::Text => 4.5,
            Kind::Ui => 3.0,
        }
    }
}

/// One foreground drawn on one background.
#[derive(Clone, Debug)]
pub struct Pair {
    pub name: &'static str,
    pub kind: Kind,
    pub fg: Rgba,
    pub bg: Rgba,
}

impl Pair {
    pub fn ratio(&self) -> f32 {
        ratio(self.fg, self.bg)
    }

    pub fn passes(&self) -> bool {
        self.ratio() >= self.kind.minimum()
    }

    /// The pair's name in the user's language, in lower case for the middle
    /// of a sentence. `name` stays the English one, for the contrast table.
    pub fn label(&self) -> gpui_kit::SharedString {
        let id = format!("contrast-{}", self.name.to_lowercase().replace(' ', "-"));
        crate::i18n::text(&id, &[])
    }
}

/// `top` composited over the opaque `bottom`.
pub fn over(top: Rgba, bottom: Rgba) -> Rgba {
    let mix = |t: f32, b: f32| t * top.a + b * (1. - top.a);
    Rgba {
        r: mix(top.r, bottom.r),
        g: mix(top.g, bottom.g),
        b: mix(top.b, bottom.b),
        a: 1.,
    }
}

fn luminance(color: Rgba) -> f32 {
    fn channel(c: f32) -> f32 {
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

/// The WCAG 2.1 contrast ratio of two opaque colors.
pub fn ratio(a: Rgba, b: Rgba) -> f32 {
    let (la, lb) = (luminance(a) + 0.05, luminance(b) + 0.05);
    la.max(lb) / la.min(lb)
}

/// The quietest opaque step of `fg` toward `page` that still reads at
/// `minimum` on every one of `surfaces`, for secondary text that must stay
/// readable; `fg` itself when even it falls short.
pub fn quietest(fg: Rgba, page: Rgba, surfaces: &[Rgba], minimum: f32) -> Rgba {
    let reads = |color: Rgba| surfaces.iter().all(|bg| ratio(color, *bg) >= minimum);
    let mut quietest = over(fg, page);
    for step in 1..=40 {
        let next = over(fg.opacity(1. - step as f32 * 0.02), page);
        if !reads(next) {
            break;
        }
        quietest = next;
    }
    quietest
}

/// The composer's placeholder: the quietest step of the text color toward
/// the composer's surface that still reads at 4.5:1 on it, as WCAG holds
/// placeholders to, so it stays a step quieter than typed text.
pub fn composer_placeholder(c: &UiColors) -> Rgba {
    let mut quietest = over(c.foreground, c.background);
    for step in 1..100 {
        let next = over(c.foreground.opacity(1. - step as f32 * 0.01), c.background);
        if ratio(next, c.background) < 4.5 {
            break;
        }
        quietest = next;
    }
    quietest
}

/// "Last reply …" in a thread's footer: quieter than the reply count, and
/// 4.5:1 on the transcript, a hovered post and the hovered footer.
pub fn thread_last_reply(c: &UiColors) -> Rgba {
    let hovered_post = over(c.muted.opacity(0.5), c.background);
    quietest(
        c.muted_foreground,
        c.background,
        &[c.background, hovered_post, c.accent],
        4.5,
    )
}

/// "11 new" in a thread's footer and in the Threads list: the accent, a
/// step or more toward the text color where a style's accent alone would
/// not read at 4.5:1 on the transcript, a hovered post or the hovered
/// footer.
pub fn new_replies(c: &UiColors) -> Rgba {
    let hovered_post = over(c.muted.opacity(0.5), c.background);
    let surfaces = [c.background, hovered_post, c.accent];
    (0..=20)
        .map(|step| over(c.foreground.opacity(step as f32 * 0.05), c.primary))
        .find(|color| surfaces.iter().all(|bg| ratio(*color, *bg) >= 4.5))
        .unwrap_or(c.foreground)
}

/// Every pair the app draws in `mode`. Translucent fills (hover, mention
/// and error tints) are composited over the surface they sit on.
pub fn pairs(mode: ThemeMode) -> Vec<Pair> {
    pairs_of(&theme(mode).colors, &Palette::for_mode(mode))
}

/// Every pair the app draws with colors `c` and palette `p`, such as an
/// imported Mattermost theme's (#214).
pub fn pairs_of(c: &UiColors, p: &Palette) -> Vec<Pair> {
    let c = *c;
    // gpuicn's Message: mention rows tint the mention highlight at 6%,
    // hover is muted at 50%; chips tint the link color at 10%. Matty's
    // offline banner tints destructive at 8%.
    let mention = over(c.mention_highlight().opacity(0.06), c.background);
    let hover = over(c.muted.opacity(0.5), c.background);
    let error = over(c.destructive.opacity(0.08), c.background);
    let chip = over(c.link().opacity(0.1), c.background);
    let text = |name, fg, bg| Pair {
        name,
        kind: Kind::Text,
        fg,
        bg,
    };
    let ui = |name, fg, bg| Pair {
        name,
        kind: Kind::Ui,
        fg,
        bg,
    };
    let last_reply = thread_last_reply(&c);
    let new_replies = new_replies(&c);
    vec![
        text("Message text", c.foreground, c.background),
        text("Last reply in a thread footer", last_reply, c.background),
        text("Last reply on a hovered post", last_reply, hover),
        text("New replies under a post", new_replies, c.background),
        text("New replies on a hovered post", new_replies, hover),
        text("New replies on the hovered footer", new_replies, c.accent),
        text(
            "Last reply on a hovered thread footer",
            last_reply,
            c.accent,
        ),
        text(
            "Composer placeholder",
            composer_placeholder(&c),
            c.background,
        ),
        text(
            "Timestamps and muted text",
            c.muted_foreground,
            c.background,
        ),
        text("Message text on a mention row", c.foreground, mention),
        text("Timestamps on a mention row", c.muted_foreground, mention),
        text("Timestamps on a hovered row", c.muted_foreground, hover),
        text("Mention chip", c.link(), chip),
        text(
            "Mention of you",
            c.mention_highlight_foreground(),
            c.mention_highlight(),
        ),
        text("Links", c.link(), c.background),
        text("Links on cards", c.link(), c.card),
        text("New messages line", c.new_messages(), c.background),
        text("Errors", c.destructive, c.background),
        text("Error banner", c.destructive, error),
        text("Success text", c.success, c.background),
        text("Warning text", c.warning, c.background),
        text("Information text", c.info, c.background),
        text("Sidebar text", c.sidebar_foreground, c.sidebar),
        text(
            "Sidebar muted text",
            c.sidebar_muted_foreground(),
            c.sidebar,
        ),
        text(
            "Selected sidebar row",
            c.sidebar_accent_foreground,
            p.sidebar_selected,
        ),
        text(
            "Hovered sidebar row",
            c.sidebar_accent_foreground,
            c.sidebar_accent,
        ),
        text(
            "Muted text on a hovered sidebar row",
            c.sidebar_muted_foreground(),
            c.sidebar_accent,
        ),
        text("Hovered list row", c.foreground, c.accent),
        text(
            "Muted text on a hovered list row",
            c.muted_foreground,
            c.accent,
        ),
        text("Muted surfaces", c.muted_foreground, c.muted),
        text("Cards", c.card_foreground, c.card),
        text("Muted text on cards", c.muted_foreground, c.card),
        text("Menus and popovers", c.popover_foreground, c.popover),
        text("Muted text in popovers", c.muted_foreground, c.popover),
        text(
            "Primary buttons and badges",
            c.primary_foreground,
            c.primary,
        ),
        text("Secondary buttons", c.secondary_foreground, c.secondary),
        text(
            "Destructive buttons",
            c.destructive_foreground,
            c.destructive,
        ),
        ui("Primary buttons on the window", c.primary, c.background),
        ui("Focus ring on the window", c.ring, c.background),
        ui("Focus ring in the sidebar", c.sidebar_ring, c.sidebar),
        ui("Focus ring in popovers", c.ring, c.popover),
        text(
            "Mention count on the sidebar",
            c.sidebar_badge_foreground(),
            c.sidebar_badge(),
        ),
        ui("Unread badge on the sidebar", c.sidebar_badge(), c.sidebar),
        ui("Muted channels", p.sidebar_faint, c.sidebar),
        ui("Online dot", p.sidebar_online, c.sidebar),
        ui("Away dot", p.sidebar_away, c.sidebar),
        ui("Do not disturb dot", p.sidebar_dnd, c.sidebar),
        ui("Offline ring", c.sidebar_muted_foreground(), c.sidebar),
        ui("Online dot on messages", p.online, c.background),
        ui("Away dot on messages", p.away, c.background),
        ui("Do not disturb dot on messages", p.dnd, c.background),
    ]
}

/// The Markdown table for `docs/accessibility/contrast.md`.
pub fn table() -> String {
    let mut out = String::from(
        "# Contrast\n\n\
         Every foreground/background pair Matty draws, with its WCAG 2.1 \
         contrast ratio. Text needs 4.5:1 and other UI (focus rings, \
         presence dots, badges) needs 3:1. Translucent fills are composited \
         over the surface they sit on. The name of a channel you muted is \
         dimmed on purpose and held to 3:1.\n\n\
         The tables are for the default theme. Every built-in theme, in \
         light and dark and at both contrast levels, is held to the same \
         minimums by the tests in `crates/matty-app/src/style/palette.rs`, \
         and Settings shows the result for a theme you make.\n\n\
         This file is generated by `crates/matty-app/src/contrast.rs`. To \
         refresh it, run\n\
         `MATTY_WRITE_CONTRAST=1 cargo test -p matty-app contrast`.\n",
    );
    for (mode, title) in [(ThemeMode::Light, "Light"), (ThemeMode::Dark, "Dark")] {
        out.push_str(&format!(
            "\n## {title}\n\n| Pair | Kind | Ratio | Minimum |\n|---|---|---|---|\n"
        ));
        for pair in pairs(mode) {
            let kind = match pair.kind {
                Kind::Text => "Text",
                Kind::Ui => "UI",
            };
            out.push_str(&format!(
                "| {} | {kind} | {:.2}:1 | {}:1 |\n",
                pair.name,
                pair.ratio(),
                pair.kind.minimum()
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Last reply" in a thread footer reads at 4.5:1 on the transcript, a
    /// hovered post and the hovered footer in every built-in theme, light
    /// and dark, and stays quieter than the reply count beside it.
    #[test]
    fn a_thread_last_reply_reads_on_every_row_it_sits_on() {
        for preset in crate::style::Preset::ALL {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                let c = crate::style::theme_for(preset, mode).colors;
                let last = thread_last_reply(&c);
                let hovered_post = over(c.muted.opacity(0.5), c.background);
                for (surface, bg) in [
                    ("page", c.background),
                    ("hovered post", hovered_post),
                    ("hovered footer", c.accent),
                ] {
                    let ratio = ratio(last, bg);
                    assert!(ratio >= 4.5, "{preset:?} {mode:?} on {surface}: {ratio:.2}");
                    // "11 new" beside the reply count.
                    let new = super::ratio(new_replies(&c), bg);
                    assert!(
                        new >= 4.5,
                        "{preset:?} {mode:?} on {surface}: {new:.2} for new"
                    );
                }
                assert!(
                    ratio(last, c.background)
                        <= ratio(over(c.muted_foreground, c.background), c.background),
                    "{preset:?} {mode:?}: no louder than the count"
                );
            }
        }
    }

    /// The placeholder reads at 4.5:1 in every built-in theme, light and
    /// dark, and stays quieter than the text typed over it.
    #[test]
    fn the_composer_placeholder_reads_and_stays_quieter_than_text() {
        for preset in crate::style::Preset::ALL {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                let c = crate::style::theme_for(preset, mode).colors;
                let hint = ratio(composer_placeholder(&c), c.background);
                let text = ratio(c.foreground, c.background);
                assert!(hint >= 4.5, "{preset:?} {mode:?}: {hint:.2}");
                assert!(
                    hint < text - 1.,
                    "{preset:?} {mode:?}: {hint:.2} against the text's {text:.2}"
                );
            }
        }
    }

    #[test]
    fn every_pair_has_a_translatable_name() {
        for pair in pairs(ThemeMode::Light) {
            assert!(
                !pair.label().starts_with("contrast-"),
                "contrast.ftl lacks {:?}",
                pair.name
            );
        }
    }

    const DOC: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/accessibility/contrast.md"
    );

    #[test]
    fn contrast_pairs_meet_wcag_aa() {
        let failing: Vec<String> = [ThemeMode::Light, ThemeMode::Dark]
            .into_iter()
            .flat_map(|mode| {
                pairs(mode)
                    .into_iter()
                    .filter(|pair| !pair.passes())
                    .map(move |pair| {
                        format!(
                            "{mode:?} {}: {:.2} < {}",
                            pair.name,
                            pair.ratio(),
                            pair.kind.minimum()
                        )
                    })
            })
            .collect();
        assert!(failing.is_empty(), "{}", failing.join("\n"));
    }

    #[test]
    fn contrast_table_is_current() {
        let table = table();
        if std::env::var_os("MATTY_WRITE_CONTRAST").is_some() {
            std::fs::write(DOC, &table).unwrap();
        }
        let doc = std::fs::read_to_string(DOC).unwrap_or_default();
        assert!(
            doc == table,
            "docs/accessibility/contrast.md is out of date; run \
             MATTY_WRITE_CONTRAST=1 cargo test -p matty-app contrast"
        );
    }

    #[test]
    fn over_composites_alpha() {
        let white = Rgba {
            r: 1.,
            g: 1.,
            b: 1.,
            a: 1.,
        };
        let black = Rgba {
            r: 0.,
            g: 0.,
            b: 0.,
            a: 0.5,
        };
        let grey = over(black, white);
        assert!((grey.r - 0.5).abs() < 1e-6 && grey.a == 1.);
        assert!((ratio(white, white) - 1.).abs() < 1e-6);
    }
}
