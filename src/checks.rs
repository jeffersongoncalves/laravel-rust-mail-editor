//! Quality, spam-score, accessibility and link checks.

use std::sync::LazyLock;

use laravel::http::client;
use laravel::time::ToSpan;
use regex::Regex;
use serde::Serialize;
use serde_json::Value;

use crate::render::{
    Block, estimated_size, first_of, has_type, strip_tags, to_int, to_str, truthy,
};

/// One result of [`quality_check`], [`spam_score`] or [`accessibility_check`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    pub label: String,
    /// `ok`, `warning` or `error`.
    pub status: String,
    pub message: String,
    /// The deduction ([`spam_score`] only).
    pub points: i32,
    /// The WCAG criterion ([`accessibility_check`] only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wcag: Option<String>,
}

fn check(status: &str, label: &str, message: impl Into<String>, points: i32) -> Check {
    Check {
        label: label.to_owned(),
        status: status.to_owned(),
        message: message.into(),
        points,
        wcag: None,
    }
}

fn ok(label: &str, message: &str) -> Check {
    check("ok", label, message, 0)
}

fn warn(label: &str, message: impl Into<String>, points: i32) -> Check {
    check("warning", label, message, points)
}

fn fail(label: &str, message: impl Into<String>, points: i32) -> Check {
    check("error", label, message, points)
}

fn chars(text: &str) -> usize {
    text.chars().count()
}

fn prop<'a>(block: &'a Block, key: &str) -> Option<&'a Value> {
    block.props.get(key).filter(|v| !v.is_null())
}

/// The subject plus every top-level string prop.
fn all_text(subject: &str, blocks: &[Block], lower: bool) -> String {
    let mut text = subject.to_owned();
    for value in blocks.iter().flat_map(|b| b.props.values()) {
        if let Value::String(s) = value {
            text.push(' ');
            text.push_str(s);
        }
    }
    if lower { text.to_lowercase() } else { text }
}

fn missing_alts(blocks: &[Block]) -> usize {
    blocks
        .iter()
        .filter(|b| {
            (b.kind == "image" && !truthy(b.props.get("alt")))
                || (b.kind == "product-card"
                    && !truthy(b.props.get("image_alt"))
                    && truthy(b.props.get("image_src")))
        })
        .count()
}

fn small_fonts(blocks: &[Block], limit: i64) -> usize {
    blocks
        .iter()
        .filter(|b| {
            prop(b, "font_size").is_some_and(|size| to_int(size) < limit)
                && b.kind != "footer"
                && b.kind != "preheader"
        })
        .count()
}

fn first_five(words: &[&str]) -> String {
    words[..words.len().min(5)].join(", ")
}

const QUALITY_SPAM_WORDS: [&str; 16] = [
    "free",
    "grátis",
    "gratuito",
    "100%",
    "act now",
    "limited time",
    "click here",
    "buy now",
    "order now",
    "don't miss",
    "urgent",
    "congratulations",
    "winner",
    "prize",
    "cash",
    "guarantee",
];

/// The pre-send checklist: preheader, unsubscribe link, alt text, subject, size, button URLs,
/// hosted images, font size and spam words.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn quality_check(subject: &str, blocks: &[Block]) -> Vec<Check> {
    let mut checks = Vec::new();

    checks.push(match first_of(blocks, "preheader") {
        None => warn("Preheader", "No preheader block found. Recommended to improve open rates.", 0),
        Some(pre) => match chars(&pre.props.get("text").map(to_str).unwrap_or_default()) {
            n if n < 30 => warn("Preheader", format!("Preheader too short ({n} chars). Recommended: 30-90 characters."), 0),
            n if n > 90 => warn("Preheader", format!("Preheader too long ({n} chars). May be truncated. Recommended: 30-90 characters."), 0),
            _ => ok("Preheader", "Preheader looks good."),
        },
    });

    checks.push(match first_of(blocks, "footer") {
        None => fail(
            "Unsubscribe",
            "No footer block found. Unsubscribe link is required by law (CAN-SPAM/LGPD).",
            0,
        ),
        Some(footer) if !truthy(footer.props.get("unsubscribe_url")) => fail(
            "Unsubscribe",
            "Footer has no unsubscribe URL. Required by law.",
            0,
        ),
        Some(_) => ok("Unsubscribe", "Unsubscribe link present."),
    });

    checks.push(match missing_alts(blocks) {
        0 => ok("Image Alt Text", "All images have alt text."),
        n => warn(
            "Image Alt Text",
            format!("{n} image(s) without alt text. Required for accessibility."),
            0,
        ),
    });

    let n = chars(subject);
    let upper = subject.chars().filter(char::is_ascii_uppercase).count();
    #[allow(clippy::cast_precision_loss)]
    let caps_ratio = upper as f64 / n.max(1) as f64;
    checks.push(if n < 20 {
        warn(
            "Subject Line",
            format!("Subject too short ({n} chars). Recommended: 20-60 characters."),
            0,
        )
    } else if n > 60 {
        warn(
            "Subject Line",
            format!(
                "Subject too long ({n} chars). May be truncated. Recommended: 20-60 characters."
            ),
            0,
        )
    } else if caps_ratio > 0.5 {
        warn(
            "Subject Line",
            "Subject has excessive ALL CAPS. This may trigger spam filters.",
            0,
        )
    } else {
        ok("Subject Line", "Subject line looks good.")
    });

    checks.push(if estimated_size(blocks) > 102_400.0 {
        warn(
            "HTML Size",
            "Template may exceed 100KB. Some clients (Gmail) clip larger emails.",
            0,
        )
    } else {
        ok("HTML Size", "Template size is within limits.")
    });

    let invalid = blocks
        .iter()
        .filter(|b| {
            let key = match b.kind.as_str() {
                "button" => "url",
                "hero" | "product-card" => "cta_url",
                _ => return false,
            };
            let url = b.props.get(key).map(to_str).unwrap_or_default();
            ["#", "", "http://", "https://"].contains(&url.as_str())
        })
        .count();
    checks.push(match invalid {
        0 => ok("Button URLs", "All buttons have valid URLs."),
        n => fail(
            "Button URLs",
            format!("{n} button(s) with empty or placeholder URL (#)."),
            0,
        ),
    });

    let local = blocks
        .iter()
        .filter(|b| {
            let key = match b.kind.as_str() {
                "image" => "src",
                "hero" => "bg_image",
                "product-card" => "image_src",
                "video-thumb" => "thumb_src",
                "header" => "logo_src",
                _ => return false,
            };
            let src = b.props.get(key).map(to_str).unwrap_or_default();
            truthy(b.props.get(key))
                && (src.contains("localhost")
                    || src.contains("127.0.0.1")
                    || !src.starts_with("http"))
        })
        .count();
    checks.push(match local {
        0 => ok("Images Hosted", "All images use hosted URLs."),
        n => fail(
            "Images Hosted",
            format!(
                "{n} image(s) using localhost or relative URLs. Must use publicly hosted URLs."
            ),
            0,
        ),
    });

    checks.push(match small_fonts(blocks, 13) {
        0 => ok("Font Size", "All font sizes are readable."),
        n => warn(
            "Font Size",
            format!("{n} block(s) with font size below 13px. May be hard to read on mobile."),
            0,
        ),
    });

    let text = all_text(subject, blocks, true);
    let found: Vec<&str> = QUALITY_SPAM_WORDS
        .into_iter()
        .filter(|w| text.contains(w))
        .collect();
    checks.push(if found.len() > 3 || text.matches('!').count() > 5 {
        warn(
            "Spam Score",
            format!(
                "Potential spam triggers detected: {}. Excessive use may affect deliverability.",
                first_five(&found)
            ),
            0,
        )
    } else {
        ok("Spam Score", "No significant spam triggers detected.")
    });
    checks
}

const SPAM_WORDS_HIGH: [&str; 31] = [
    "act now",
    "apply now",
    "buy direct",
    "buy now",
    "click below",
    "click here",
    "click now",
    "direct email",
    "don't delete",
    "don't miss",
    "exclusive deal",
    "expire",
    "free",
    "grátis",
    "gratuito",
    "great offer",
    "increase",
    "incredible deal",
    "limited time",
    "new customers only",
    "no obligation",
    "offer expires",
    "once in a lifetime",
    "order now",
    "please read",
    "special promotion",
    "urgent",
    "what are you waiting for",
    "while supplies last",
    "winner",
    "you have been selected",
];

const SPAM_WORDS_MEDIUM: [&str; 34] = [
    "100%",
    "additional income",
    "be your own boss",
    "cash",
    "congratulations",
    "credit",
    "discount",
    "double your",
    "earn extra",
    "extra cash",
    "fast cash",
    "financial freedom",
    "guarantee",
    "income",
    "investment",
    "lowest price",
    "luxury",
    "money back",
    "no catch",
    "no cost",
    "no fees",
    "no strings",
    "obligation",
    "prize",
    "profit",
    "promise",
    "risk free",
    "satisfaction",
    "save big",
    "save up to",
    "special offer",
    "trial",
    "unlimited",
    "unsecured",
];

static CAPS_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[A-Z]{3,}\b").expect("regex"));
static SHORTENER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(bit\.ly|tinyurl|goo\.gl|t\.co|ow\.ly|is\.gd)\b").expect("regex")
});
static IP_URL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"https?://\d+\.\d+\.\d+\.\d+").expect("regex"));

/// A deliverability score from 0 to 100 (100 minus the checks' deductions) and the twelve checks
/// behind it.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn spam_score(subject: &str, blocks: &[Block]) -> (i32, Vec<Check>) {
    let mut checks = Vec::new();

    let mut text_len = 0;
    let mut images = 0;
    for b in blocks {
        if ["paragraph", "heading", "alert", "testimonial", "list"].contains(&b.kind.as_str()) {
            let text = prop(b, "html")
                .or_else(|| prop(b, "text"))
                .map(to_str)
                .unwrap_or_default();
            text_len += chars(&strip_tags(&text));
        }
        if ["image", "hero", "product-card", "video-thumb", "logo-grid"].contains(&b.kind.as_str())
        {
            images += 1;
        }
    }
    checks.push(if text_len == 0 && images > 0 {
        fail("Text/Image Ratio", "Email is image-only. Add text content \u{2014} image-only emails are flagged by spam filters.", -25)
    } else if images > 0 && text_len < 100 {
        warn("Text/Image Ratio", "Very low text-to-image ratio. Recommended: at least 60% text, 40% images.", -10)
    } else {
        ok("Text/Image Ratio", "Good text-to-image ratio.")
    });

    let lower = all_text(subject, blocks, true);
    let high: Vec<&str> = SPAM_WORDS_HIGH
        .into_iter()
        .filter(|w| lower.contains(w))
        .collect();
    let medium: Vec<&str> = SPAM_WORDS_MEDIUM
        .into_iter()
        .filter(|w| lower.contains(w))
        .collect();
    let total = high.len() + medium.len();
    checks.push(if total == 0 {
        ok("Spam Words", "No spam trigger words detected.")
    } else {
        let words: Vec<&str> = high.iter().chain(&medium).copied().collect();
        let points = -i32::try_from(high.len() * 5 + medium.len() * 2)
            .unwrap_or(30)
            .min(30);
        let message = format!(
            "Found {total} spam trigger word(s): {}.",
            first_five(&words)
        );
        if total > 5 {
            fail("Spam Words", message, points)
        } else {
            warn("Spam Words", message, points)
        }
    });

    let text = all_text(subject, blocks, false);
    checks.push(match text.matches('!').count() {
        n if n > 10 => fail(
            "Exclamation Marks",
            format!("Excessive exclamation marks ({n}). This is a strong spam signal."),
            -15,
        ),
        n if n > 5 => warn(
            "Exclamation Marks",
            format!("Multiple exclamation marks ({n}). Try to reduce them."),
            -5,
        ),
        _ => ok("Exclamation Marks", "Exclamation usage is reasonable."),
    });

    checks.push(match CAPS_WORD.find_iter(&text).count() {
        n if n > 10 => fail(
            "ALL CAPS",
            format!("Excessive ALL CAPS words ({n}). Major spam trigger."),
            -15,
        ),
        n if n > 3 => warn(
            "ALL CAPS",
            format!("Multiple ALL CAPS words ({n}). Reduce usage."),
            -5,
        ),
        _ => ok("ALL CAPS", "No excessive capitalization."),
    });

    checks.push(match chars(subject) {
        0 => fail(
            "Subject Line",
            "No subject line. This will likely be flagged as spam.",
            -20,
        ),
        n if n < 20 => warn(
            "Subject Line",
            format!("Subject too short ({n} chars). Recommended: 20-60 characters."),
            -5,
        ),
        n if n > 60 => warn(
            "Subject Line",
            format!("Subject too long ({n} chars). May be truncated on mobile."),
            -3,
        ),
        _ => ok("Subject Line", "Subject line length is good."),
    });

    checks.push(match first_of(blocks, "preheader") {
        None => warn(
            "Preheader",
            "No preheader text. Adding one improves open rates.",
            -3,
        ),
        Some(pre) => match chars(&pre.props.get("text").map(to_str).unwrap_or_default()) {
            n if !(30..=90).contains(&n) => warn(
                "Preheader",
                format!("Preheader length ({n} chars) outside optimal range (30-90)."),
                -2,
            ),
            _ => ok("Preheader", "Preheader looks good."),
        },
    });

    checks.push(match first_of(blocks, "footer") {
        None => fail(
            "Unsubscribe",
            "No footer with unsubscribe link. Required by CAN-SPAM/LGPD.",
            -20,
        ),
        Some(footer) if !truthy(footer.props.get("unsubscribe_url")) => {
            fail("Unsubscribe", "Footer has no unsubscribe URL.", -15)
        }
        Some(_) => ok("Unsubscribe", "Unsubscribe link present."),
    });

    checks.push(match missing_alts(blocks) {
        0 => ok("Image Alt Text", "All images have alt text."),
        n => warn(
            "Image Alt Text",
            format!("{n} image(s) without alt text."),
            -i32::try_from(n * 2).unwrap_or(i32::MAX),
        ),
    });

    let size = estimated_size(blocks);
    checks.push(if size > 102_400.0 {
        fail(
            "Email Size",
            "Template may exceed 100KB. Gmail clips larger emails.",
            -10,
        )
    } else if size > 80_000.0 {
        warn("Email Size", "Template approaching 100KB limit.", -3)
    } else {
        ok("Email Size", "Email size is within limits.")
    });

    let mut issues: Vec<&str> = Vec::new();
    for value in blocks.iter().flat_map(|b| b.props.values()) {
        let Some(url) = value.as_str().filter(|s| s.starts_with("http")) else {
            continue;
        };
        if SHORTENER.is_match(url) {
            issues.push("URL shortener detected");
        }
        if IP_URL.is_match(url) {
            issues.push("IP-based URL detected");
        }
    }
    checks.push(if issues.is_empty() {
        ok("URL Patterns", "All URLs look clean.")
    } else {
        let points = -i32::try_from(issues.len() * 5).unwrap_or(i32::MAX);
        let mut unique = issues.clone();
        unique.sort_unstable();
        unique.dedup();
        warn(
            "URL Patterns",
            format!("Suspicious URL patterns: {}.", unique.join(", ")),
            points,
        )
    });

    let hidden = blocks.iter().any(|b| {
        prop(b, "color")
            .or_else(|| prop(b, "text_color"))
            .and_then(Value::as_str)
            .is_some_and(|c| {
                ["#ffffff", "#fff", "#fefefe", "#fafafa"].contains(&c.to_lowercase().as_str())
            })
            && b.kind != "preheader"
    });
    checks.push(if hidden {
        warn(
            "Hidden Text",
            "Detected near-white font color. This can trigger spam filters.",
            -10,
        )
    } else {
        ok("Hidden Text", "No hidden text detected.")
    });

    let mut links = 0;
    for b in blocks {
        if ["button", "hero", "product-card"].contains(&b.kind.as_str()) {
            links += 1;
        }
        if b.kind == "paragraph" {
            links += b
                .props
                .get("html")
                .map(to_str)
                .unwrap_or_default()
                .to_lowercase()
                .matches("<a ")
                .count();
        }
    }
    checks.push(if links > 15 {
        warn(
            "Link Density",
            format!("High number of links ({links}). Excessive links can trigger spam filters."),
            -5,
        )
    } else {
        ok("Link Density", "Link density is reasonable.")
    });

    let score = 100 + checks.iter().map(|c| c.points).sum::<i32>();
    (score.max(0), checks)
}

static RTL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\x{0600}-\x{06FF}\x{0590}-\x{05FF}]").expect("regex"));

/// The WCAG checks: alt text, contrast, font sizes, link text, heading order, button labels,
/// text direction and data tables.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn accessibility_check(blocks: &[Block]) -> Vec<Check> {
    let wcag = |mut c: Check, criterion: &str| {
        c.wcag = Some(criterion.to_owned());
        c
    };
    let mut checks = Vec::new();

    let missing = blocks
        .iter()
        .filter(|b| {
            let (src, alt) = match b.kind.as_str() {
                "image" => ("src", "alt"),
                "product-card" => ("image_src", "image_alt"),
                "header" => ("logo_src", "logo_alt"),
                _ => return false,
            };
            truthy(b.props.get(src)) && !truthy(b.props.get(alt))
        })
        .count();
    checks.push(wcag(
        match missing {
            0 => ok("Image Alt Text", "All images have alt text."),
            n => fail(
                "Image Alt Text",
                format!(
                    "{n} image(s) missing alt text. Screen readers cannot describe these images."
                ),
                0,
            ),
        },
        "1.1.1",
    ));

    let mut low = Vec::new();
    for b in blocks {
        let text = prop(b, "color").or_else(|| prop(b, "text_color"));
        let bg = prop(b, "bg_color");
        if truthy(text) && truthy(bg) {
            let ratio =
                contrast_ratio(&to_str(text.expect("truthy")), &to_str(bg.expect("truthy")));
            if ratio < 4.5 {
                low.push(format!(
                    "{} block: contrast ratio {}:1 (minimum 4.5:1)",
                    b.kind,
                    crate::render::number(ratio)
                ));
            }
        }
        if ["button", "hero", "product-card"].contains(&b.kind.as_str()) {
            let bg = prop(b, "bg_color").or_else(|| prop(b, "cta_bg_color"));
            let text = prop(b, "text_color").or_else(|| prop(b, "cta_text_color"));
            if truthy(bg) && truthy(text) {
                let ratio =
                    contrast_ratio(&to_str(text.expect("truthy")), &to_str(bg.expect("truthy")));
                if ratio < 4.5 {
                    low.push(format!(
                        "{} button: contrast ratio {}:1",
                        b.kind,
                        crate::render::number(ratio)
                    ));
                }
            }
        }
    }
    checks.push(wcag(
        if low.is_empty() {
            ok("Color Contrast", "Color contrast meets WCAG AA standards.")
        } else {
            warn(
                "Color Contrast",
                format!(
                    "Low contrast detected: {}.",
                    low[..low.len().min(3)].join("; ")
                ),
                0,
            )
        },
        "1.4.3",
    ));

    checks.push(wcag(
        match small_fonts(blocks, 14) {
            0 => ok("Font Sizes", "All font sizes are accessible."),
            n => warn(
                "Font Sizes",
                format!(
                    "{n} block(s) with font size below 14px. May be hard to read on mobile devices."
                ),
                0,
            ),
        },
        "1.4.4",
    ));

    let generic = [
        "click here",
        "here",
        "read more",
        "learn more",
        "link",
        "more",
    ];
    let mut vague = 0;
    for b in blocks {
        if b.kind == "button"
            && generic.contains(
                &b.props
                    .get("text")
                    .map(to_str)
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase()
                    .as_str(),
            )
        {
            vague += 1;
        }
        if b.kind == "paragraph" {
            let html = b
                .props
                .get("html")
                .map(to_str)
                .unwrap_or_default()
                .to_lowercase();
            for g in generic {
                let re = Regex::new(&format!(r"(?i)<a[^>]*>\s*{}\s*</a>", regex::escape(g)))
                    .expect("regex");
                if re.is_match(&html) {
                    vague += 1;
                }
            }
        }
    }
    checks.push(wcag(
        match vague {
            0 => ok("Link Text", "All links have descriptive text."),
            n => warn("Link Text", format!("{n} link(s) with generic text (e.g., \"click here\"). Use descriptive text for screen readers."), 0),
        },
        "2.4.4",
    ));

    let levels: Vec<i64> = blocks
        .iter()
        .filter(|b| b.kind == "heading")
        .map(|b| {
            let level = prop(b, "level")
                .map_or_else(|| "h2".to_owned(), to_str)
                .replace('h', "");
            to_int(&Value::String(level))
        })
        .collect();
    let skip = levels.windows(2).any(|w| w[1] > w[0] + 1);
    checks.push(wcag(
        if levels.is_empty() {
            ok("Heading Hierarchy", "No heading hierarchy issues.")
        } else if skip {
            warn("Heading Hierarchy", "Heading levels are skipped (e.g., h1 to h3). Use sequential levels for screen readers.", 0)
        } else {
            ok("Heading Hierarchy", "Heading hierarchy is correct.")
        },
        "1.3.1",
    ));

    let unlabeled = blocks
        .iter()
        .filter(|b| {
            let key = match b.kind.as_str() {
                "button" => "text",
                "hero" | "product-card" => "cta_text",
                _ => return false,
            };
            b.props
                .get(key)
                .map(to_str)
                .unwrap_or_default()
                .trim()
                .is_empty()
        })
        .count();
    checks.push(wcag(
        match unlabeled {
            0 => ok("Button Labels", "All buttons have labels."),
            n => fail(
                "Button Labels",
                format!("{n} button(s) without visible text. Buttons must have labels."),
                0,
            ),
        },
        "4.1.2",
    ));

    let rtl = blocks
        .iter()
        .flat_map(|b| b.props.values())
        .any(|v| v.as_str().is_some_and(|s| RTL.is_match(s)));
    checks.push(wcag(
        if rtl {
            warn(
                "Text Direction",
                "RTL text detected. Ensure dir=\"rtl\" is set for right-to-left content sections.",
                0,
            )
        } else {
            ok("Text Direction", "No text direction issues.")
        },
        "1.3.2",
    ));

    checks.push(wcag(
        if has_type(blocks, "data-table") {
            ok(
                "Data Tables",
                "Data tables use proper table markup with headers.",
            )
        } else {
            ok("Data Tables", "No data table issues.")
        },
        "1.3.1",
    ));
    checks
}

/// The WCAG contrast ratio of two hex colors, rounded to one decimal.
#[must_use]
pub fn contrast_ratio(a: &str, b: &str) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    ((la.max(lb) + 0.05) / (la.min(lb) + 0.05) * 10.0).round() / 10.0
}

fn luminance(hex: &str) -> f64 {
    let hex = hex.trim_start_matches('#');
    let hex: String = if hex.len() == 3 {
        hex.chars().flat_map(|c| [c, c]).collect()
    } else {
        hex.to_owned()
    };
    if hex.len() != 6 || !hex.is_ascii() {
        return 0.0;
    }
    let channel = |range: std::ops::Range<usize>| {
        let c = f64::from(u8::from_str_radix(&hex[range], 16).unwrap_or(0)) / 255.0;
        if c <= 0.039_28 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(0..2) + 0.7152 * channel(2..4) + 0.0722 * channel(4..6)
}

/// A URL found in a block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Link {
    pub url: String,
    pub block_type: String,
}

/// A checked [`Link`]. `status`: `ok`, `warning`, `error` or `skipped`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LinkResult {
    pub url: String,
    pub block_type: String,
    pub status: String,
    pub message: String,
}

static HREF: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)href=["']([^"']+)["']"#).expect("regex"));

/// The blocks' `http(s)` URLs (props, paragraph links, footer social links), once each.
#[must_use]
pub fn extract_links(blocks: &[Block]) -> Vec<Link> {
    let mut links: Vec<Link> = Vec::new();
    let mut add = |url: String, kind: &str| {
        if url.starts_with("http") && !links.iter().any(|l| l.url == url) {
            links.push(Link {
                url,
                block_type: kind.to_owned(),
            });
        }
    };
    for b in blocks {
        let keys: &[&str] = match b.kind.as_str() {
            "button" => &["url"],
            "hero" | "product-card" | "coupon" => &["cta_url"],
            "image" => &["link", "src"],
            "video-thumb" => &["video_url", "thumb_src"],
            "header" => &["web_link", "logo_src"],
            "footer" => &["unsubscribe_url", "web_version_url"],
            _ => &[],
        };
        for key in keys {
            add(b.props.get(*key).map(to_str).unwrap_or_default(), &b.kind);
        }
        if b.kind == "paragraph" {
            let html = b.props.get("html").map(to_str).unwrap_or_default();
            for caps in HREF.captures_iter(&html) {
                add(caps[1].to_owned(), "paragraph");
            }
        }
        if b.kind == "footer" {
            for social in crate::render::as_list(b.props.get("social_links")) {
                add(
                    social.get("url").map(to_str).unwrap_or_default(),
                    "footer (social)",
                );
            }
        }
    }
    links
}

/// Request every link (`HEAD`, then `GET` on `405`; 10 s timeout). URLs with `{{variables}}` are
/// skipped and `localhost` ones flagged without a request.
pub async fn check_links(blocks: &[Block]) -> Vec<LinkResult> {
    let mut results = Vec::new();
    for link in extract_links(blocks) {
        let (status, message) = if link.url.contains("{{") {
            (
                "skipped",
                "Contains template variable \u{2014} cannot check.".to_owned(),
            )
        } else if link.url.contains("localhost") || link.url.contains("127.0.0.1") {
            (
                "warning",
                "Development URL \u{2014} will not work in production.".to_owned(),
            )
        } else {
            let mut response = client::head(&link.url).timeout(10.seconds()).await;
            if response.as_ref().is_ok_and(|r| r.status() == 405) {
                response = client::get(&link.url).timeout(10.seconds()).await;
            }
            match response {
                Err(error) => {
                    let error: String = error.to_string().chars().take(80).collect();
                    ("error", format!("Connection failed: {error}"))
                }
                Ok(r) if (200..400).contains(&r.status().as_u16()) => (
                    "ok",
                    format!("HTTP {} \u{2014} Link is working.", r.status().as_u16()),
                ),
                Ok(r) => (
                    "error",
                    format!("HTTP {} \u{2014} Link may be broken.", r.status().as_u16()),
                ),
            }
        };
        results.push(LinkResult {
            url: link.url,
            block_type: link.block_type,
            status: status.to_owned(),
            message,
        });
    }
    results
}
