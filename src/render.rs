//! Blocks, their views, the variable syntax, the plain-text version and themes.

use std::sync::LazyLock;

use minijinja::value::{Serde, ValueKind};
use minijinja::{AutoEscape, Environment, UndefinedBehavior, context};
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// A block's (or the settings') values, as decoded from JSON.
pub type Props = Map<String, Value>;

/// One block of a template: `{"id": "b_x", "type": "heading", "props": {...}}`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Block {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub props: Props,
}

impl Block {
    /// A block of `kind` with `props` (a JSON object; anything else means no props).
    #[must_use]
    pub fn new(kind: impl Into<String>, props: Value) -> Self {
        Self {
            id: String::new(),
            kind: kind.into(),
            props: match props {
                Value::Object(map) => map,
                _ => Props::new(),
            },
        }
    }
}

/// A block type: its catalog entry, defaults and how it renders.
#[derive(Debug, Clone)]
pub struct BlockType {
    pub kind: String,
    pub label: String,
    pub icon: String,
    /// `structure`, `content` or `marketing`.
    pub category: String,
    pub defaults: Props,
    /// CSS the exported email's `<head>` gets once when the block is used.
    pub media_queries: String,
    /// Renders a custom block from its merged props; the built-in blocks use the bundled views.
    pub render: Option<fn(&Props) -> String>,
}

impl BlockType {
    /// A custom block: `content` category, rendered by `render`.
    #[must_use]
    pub fn new(kind: &str, label: &str, defaults: Value, render: fn(&Props) -> String) -> Self {
        builtin(kind, label, "", "content", defaults).with_render(render)
    }

    #[must_use]
    fn with_render(mut self, render: fn(&Props) -> String) -> Self {
        self.render = Some(render);
        self
    }

    /// The catalog entry: `type`, `label`, `icon`, `category`, `defaultProps`.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "type": self.kind,
            "label": self.label,
            "icon": self.icon,
            "category": self.category,
            "defaultProps": self.defaults,
        })
    }
}

fn builtin(kind: &str, label: &str, icon: &str, category: &str, defaults: Value) -> BlockType {
    BlockType {
        kind: kind.to_owned(),
        label: label.to_owned(),
        icon: icon.to_owned(),
        category: category.to_owned(),
        defaults: match defaults {
            Value::Object(map) => map,
            _ => Props::new(),
        },
        media_queries: String::new(),
        render: None,
    }
}

fn columns_query(class: &str) -> String {
    format!(
        "@media only screen and (max-width: 600px) {{ .{class} {{ display: block !important; width: 100% !important; padding-left: 0 !important; padding-right: 0 !important; }} }}"
    )
}

/// The 22 blocks of the PHP package, in its order.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn builtin_blocks() -> Vec<BlockType> {
    let mut two = builtin(
        "two-columns",
        "Two Columns",
        "heroicon-o-view-columns",
        "structure",
        json!({"left_content": "", "right_content": "", "ratio": "50-50", "gap": 16, "bg_color_left": null, "bg_color_right": null, "stack_mobile": true}),
    );
    two.media_queries = columns_query("two-col-td");
    let mut three = builtin(
        "three-columns",
        "Three Columns",
        "heroicon-o-view-columns",
        "structure",
        json!({"col1_content": "", "col2_content": "", "col3_content": "", "gap": 12, "stack_mobile": true}),
    );
    three.media_queries = columns_query("three-col-td");
    vec![
        builtin(
            "preheader",
            "Preheader",
            "heroicon-o-eye-slash",
            "structure",
            json!({"text": ""}),
        ),
        builtin(
            "header",
            "Header",
            "heroicon-o-bars-3",
            "structure",
            json!({"logo_src": "", "logo_alt": "", "bg_color": "#1A3A5C", "web_link": "", "align": "center"}),
        ),
        builtin(
            "hero",
            "Hero",
            "heroicon-o-photo",
            "marketing",
            json!({"bg_color": "#185FA5", "bg_image": null, "overlay_opacity": 0.5, "title": "", "subtitle": "", "cta_text": "", "cta_url": "", "cta_bg_color": "#ffffff", "cta_text_color": "#185FA5", "align": "center"}),
        ),
        builtin(
            "heading",
            "Heading",
            "heroicon-o-h1",
            "content",
            json!({"text": "", "level": "h2", "color": "#1a1a1a", "font_size": null, "align": "left", "font_family": "Arial, sans-serif"}),
        ),
        builtin(
            "paragraph",
            "Paragraph",
            "heroicon-o-bars-3-bottom-left",
            "content",
            json!({"html": "", "color": "#555555", "font_size": 14, "line_height": 1.7, "align": "left"}),
        ),
        builtin(
            "button",
            "Button",
            "heroicon-o-cursor-arrow-rays",
            "content",
            json!({"text": "", "url": "", "bg_color": "#378ADD", "text_color": "#ffffff", "border_radius": 4, "align": "center", "width": "auto", "font_size": 14, "padding": "12px 28px"}),
        ),
        builtin(
            "image",
            "Image",
            "heroicon-o-photo",
            "content",
            json!({"src": "", "alt": "", "link": null, "width": "100%", "align": "center", "border_radius": 0}),
        ),
        builtin(
            "divider",
            "Divider",
            "heroicon-o-minus",
            "structure",
            json!({"color": "#e8e8e8", "thickness": 1, "width": "100%", "style": "solid"}),
        ),
        builtin(
            "spacer",
            "Spacer",
            "heroicon-o-arrows-up-down",
            "structure",
            json!({"height": 24, "mobile_height": 12}),
        ),
        builtin(
            "testimonial",
            "Testimonial",
            "heroicon-o-chat-bubble-bottom-center-text",
            "marketing",
            json!({"quote": "", "author": "", "role": "", "avatar_src": null, "accent_color": "#378ADD"}),
        ),
        builtin(
            "alert",
            "Alert",
            "heroicon-o-exclamation-triangle",
            "content",
            json!({"type": "info", "text": "", "bg_color": null, "text_color": null, "border_color": null}),
        ),
        two,
        three,
        builtin(
            "footer",
            "Footer",
            "heroicon-o-bars-3-bottom-right",
            "structure",
            json!({"address": "", "unsubscribe_url": "", "unsubscribe_text": "Unsubscribe", "web_version_url": null, "copyright": null, "social_links": [], "bg_color": "#f8f9fa", "text_color": "#999999", "font_size": 11}),
        ),
        builtin(
            "list",
            "List",
            "heroicon-o-list-bullet",
            "content",
            json!({"items": [], "type": "unordered", "bullet_char": "\u{2022}", "bullet_color": "#378ADD", "indent": 0, "color": "#333333", "font_size": 14}),
        ),
        builtin(
            "video-thumb",
            "Video Thumbnail",
            "heroicon-o-play-circle",
            "marketing",
            json!({"thumb_src": "", "video_url": "", "alt": "Watch video", "width": "100%", "play_icon_color": "rgba(255,255,255,0.9)"}),
        ),
        builtin(
            "product-card",
            "Product Card",
            "heroicon-o-shopping-bag",
            "marketing",
            json!({"image_src": "", "image_alt": "", "name": "", "price": "", "old_price": "", "description": "", "cta_text": "Buy Now", "cta_url": "", "cta_bg_color": "#378ADD", "badge_text": "", "badge_bg_color": "#e53e3e"}),
        ),
        builtin(
            "rating",
            "Rating",
            "heroicon-o-star",
            "marketing",
            json!({"stars": 5, "text": "", "author": "", "star_color": "#EF9F27"}),
        ),
        builtin(
            "data-table",
            "Data Table",
            "heroicon-o-table-cells",
            "content",
            json!({"headers": [], "rows": [], "striped": true, "header_bg_color": "#378ADD", "header_text_color": "#ffffff", "stripe_color": "#f8f9fa", "font_size": 13, "border_color": "#e8e8e8"}),
        ),
        builtin(
            "coupon",
            "Coupon",
            "heroicon-o-ticket",
            "marketing",
            json!({"code": "", "discount_text": "", "expires_text": "", "bg_color": "#fff3cd", "border_color": "#EF9F27", "border_style": "dashed", "text_color": "#333333"}),
        ),
        builtin(
            "logo-grid",
            "Logo Grid",
            "heroicon-o-squares-2x2",
            "marketing",
            json!({"logos": [], "cols": 3, "grayscale": true, "cell_padding": 16}),
        ),
        builtin(
            "countdown",
            "Countdown",
            "heroicon-o-clock",
            "marketing",
            json!({"end_date": null, "timezone": "America/Sao_Paulo", "label": "Offer ends in", "style": "default", "width": 500, "height": 80, "expired_text": "Offer expired"}),
        ),
    ]
}

// ---- Views ----

macro_rules! views {
    ($($name:literal),+ $(,)?) => {
        [$(($name, include_str!(concat!("../views/", $name, ".html")))),+]
    };
}

static VIEWS: LazyLock<Environment<'static>> = LazyLock::new(|| {
    use minijinja::Value as J;
    let mut env = Environment::new();
    env.set_auto_escape_callback(|_| AutoEscape::None);
    env.set_undefined_behavior(UndefinedBehavior::Chainable);
    for (name, source) in views![
        "alert",
        "button",
        "countdown",
        "coupon",
        "data-table",
        "divider",
        "email-wrapper",
        "footer",
        "header",
        "heading",
        "hero",
        "image",
        "list",
        "logo-grid",
        "paragraph",
        "preheader",
        "preview",
        "product-card",
        "rating",
        "spacer",
        "testimonial",
        "three-columns",
        "two-columns",
        "video-thumb",
    ] {
        env.add_template(name, source)
            .expect("bundled views are valid");
    }
    // PHP's `$props['x'] ?? fallback`: missing or null takes the fallback.
    env.add_filter("d", |value: J, fallback: J| {
        if value.is_undefined() || value.is_none() {
            fallback
        } else {
            value
        }
    });
    env.add_filter("e", |value: J| escape(&j_string(&value)));
    env.add_filter("s", |value: J| j_string(&value));
    env.add_filter("aslist", j_list);
    env.add_test("truthy", |value: J| j_truthy(&value));
    env.add_test("present", |value: J| {
        !(value.is_undefined() || value.is_none())
    });
    env
});

fn j_string(value: &minijinja::Value) -> String {
    match value.kind() {
        ValueKind::Undefined | ValueKind::None => String::new(),
        ValueKind::Bool => {
            if value.is_true() {
                "1".into()
            } else {
                String::new()
            }
        }
        ValueKind::Number if value.is_integer() => value.to_string(),
        ValueKind::Number => number(f64::try_from(value.clone()).unwrap_or_default()),
        _ => value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_owned),
    }
}

fn j_truthy(value: &minijinja::Value) -> bool {
    value
        .as_str()
        .map_or_else(|| value.is_true(), |s| !s.is_empty() && s != "0")
}

fn j_list(value: minijinja::Value) -> minijinja::Value {
    use minijinja::Value as J;
    match value.kind() {
        ValueKind::Undefined | ValueKind::None => J::from(Vec::<J>::new()),
        ValueKind::Seq | ValueKind::Iterable => value,
        ValueKind::Map => J::from(
            value
                .try_iter()
                .map(|keys| {
                    keys.filter_map(|key| value.get_item(&key).ok())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
        ),
        _ => J::from(vec![value]),
    }
}

pub(crate) fn view(name: &str, props: &Props, extras: &Value) -> laravel::Result<String> {
    VIEWS
        .get_template(name)
        .and_then(|template| {
            template.render(context! {
                p => minijinja::Value::from(Serde(props)),
                x => minijinja::Value::from(Serde(extras)),
            })
        })
        .map_err(|error| laravel::Error::msg(format!("mail-editor view {name}: {error:#}")))
}

/// What the Blade views computed in `@php`, the extras a view receives as `x`.
#[allow(clippy::too_many_lines)]
pub(crate) fn prepare(kind: &str, props: &Props, app_url: &str) -> Value {
    let get = |key: &str| props.get(key).filter(|v| !v.is_null());
    let or = |key: &str, fallback: Value| get(key).cloned().unwrap_or(fallback);
    match kind {
        "alert" => {
            let (bg, border, icon) = match get("type").map(to_str).as_deref() {
                Some("warning") => ("#FAEEDA", "#854F0B", "&#9888;"),
                Some("error") => ("#FCEBEB", "#A32D2D", "&#10005;"),
                Some("success") => ("#EAF3DE", "#3B6D11", "&#10003;"),
                _ => ("#E6F1FB", "#185FA5", "&#8505;"),
            };
            json!({
                "bg": or("bg_color", json!(bg)),
                "border": or("border_color", json!(border)),
                "color": or("text_color", json!(border)),
                "icon": icon,
            })
        }
        "button" => {
            let radius = to_f64(&or("border_radius", json!("4")));
            #[allow(clippy::cast_possible_truncation)]
            let arcsize = (radius / 44.0 * 100.0).round() as i64;
            json!({ "arcsize": arcsize })
        }
        "countdown" => {
            let width = to_int(&or("width", json!(500)));
            let height = to_int(&or("height", json!(80)));
            let mut extras = json!({ "width": width, "height": height });
            if let Some(end) = get("end_date").filter(|v| truthy(Some(v))) {
                let query: String = url::form_urlencoded::Serializer::new(String::new())
                    .append_pair("end", &to_str(end))
                    .append_pair("tz", &to_str(&or("timezone", json!("America/Sao_Paulo"))))
                    .append_pair("style", &to_str(&or("style", json!("default"))))
                    .append_pair("w", &width.to_string())
                    .append_pair("h", &height.to_string())
                    .append_pair(
                        "expired",
                        &to_str(&or("expired_text", json!("Offer expired"))),
                    )
                    .finish();
                extras["url"] = json!(format!(
                    "{}/mail-editor/countdown?{query}",
                    app_url.trim_end_matches('/')
                ));
            }
            extras
        }
        "heading" => {
            // ponytail: PHP casts "h2" to 0 and renders <h1>; "h2" and 2 both mean level 2 here.
            let level = to_int(&json!(
                to_str(&or("level", json!(2)))
                    .to_lowercase()
                    .trim_start_matches('h')
            ));
            let size = match level {
                1 => 32,
                3 => 20,
                4 => 16,
                _ => 24,
            };
            json!({ "size": or("font_size", json!(size)), "tag": format!("h{}", level.clamp(1, 6)) })
        }
        "logo-grid" => {
            let cols = to_int(&or("cols", json!(3))).max(1);
            #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
            let img_width =
                (552.0 / cols as f64 - to_f64(&or("cell_padding", json!(16))) * 2.0).floor() as i64;
            let logos = as_list(get("logos"));
            let rows: Vec<Value> = logos
                .chunks(usize::try_from(cols).unwrap_or(1))
                .map(|chunk| json!({ "logos": chunk, "fill": cols - i64::try_from(chunk.len()).unwrap_or(0) }))
                .collect();
            json!({ "col_width": 100 / cols, "img_width": img_width, "rows": rows })
        }
        "rating" => {
            let stars = usize::try_from(to_int(&or("stars", json!(5))).clamp(0, 5)).unwrap_or(0);
            json!({ "stars": format!("{}{}", "\u{2605}".repeat(stars), "\u{2606}".repeat(5 - stars)) })
        }
        "spacer" => json!({ "id": format!("spacer-{}", laravel::str::random(13).to_lowercase()) }),
        "three-columns" => {
            #[allow(clippy::cast_precision_loss)]
            let half = number(to_int(&or("gap", json!(12))) as f64 / 2.0);
            json!({
                "half_gap": half,
                "cols": [or("col1_content", json!("")), or("col2_content", json!("")), or("col3_content", json!(""))],
            })
        }
        "two-columns" => {
            let (left, right) = match get("ratio").map(to_str).as_deref() {
                Some("60-40") => ("60%", "40%"),
                Some("40-60") => ("40%", "60%"),
                Some("70-30") => ("70%", "30%"),
                Some("30-70") => ("30%", "70%"),
                _ => ("50%", "50%"),
            };
            #[allow(clippy::cast_precision_loss)]
            let half = number(to_int(&or("gap", json!("16"))) as f64 / 2.0);
            json!({ "left": left, "right": right, "half_gap": half })
        }
        "video-thumb" => {
            let width = to_str(&or("width", json!("100%")));
            let img_width = if width.replace('%', "") == "100" {
                "552".to_owned()
            } else {
                width.replace("px", "")
            };
            json!({ "img_width": img_width })
        }
        _ => json!({}),
    }
}

/// The exporter's warnings: no footer, no preheader, images without alt text, size.
#[must_use]
pub fn validate(blocks: &[Block]) -> Vec<String> {
    let mut warnings = Vec::new();
    if !has_type(blocks, "footer") {
        warnings.push(
            "No Footer block found. Unsubscribe is required by law (CAN-SPAM/LGPD).".to_owned(),
        );
    }
    if !has_type(blocks, "preheader") {
        warnings.push("No Preheader block found. Recommended to improve open rates.".to_owned());
    }
    for block in blocks {
        if block.kind == "image" && !truthy(block.props.get("alt")) {
            warnings.push("Image without alt text. Required for accessibility.".to_owned());
        }
    }
    if estimated_size(blocks) > 102_400.0 {
        warnings.push("Template may exceed 100KB. Some clients clip larger emails.".to_owned());
    }
    warnings
}

pub(crate) fn has_type(blocks: &[Block], kind: &str) -> bool {
    blocks.iter().any(|b| b.kind == kind)
}

pub(crate) fn first_of<'a>(blocks: &'a [Block], kind: &str) -> Option<&'a Block> {
    blocks.iter().find(|b| b.kind == kind)
}

#[allow(clippy::cast_precision_loss)]
pub(crate) fn estimated_size(blocks: &[Block]) -> f64 {
    serde_json::to_string(blocks).map_or(0, |s| s.len()) as f64 * 1.5
}

// ---- Variables ----

static EACH_OPEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{#each\s+(\w+)\}\}").expect("regex"));
static IF_OPEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{#if\s+(\w+)\}\}").expect("regex"));
static SIMPLE_VAR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{(\w+)(?:\|([^}]*))?\}\}").expect("regex"));

/// Apply the variable syntax to `text`: `{{#each items}}{{this.name}} {{@index}}{{/each}}`,
/// `{{#if var}}a{{#else}}b{{/if}}`, then `{{name}}` and `{{name|fallback}}`. `vars` is a JSON
/// object. Unknown variables without a fallback stay as they are.
#[must_use]
pub fn process(text: &str, vars: &Value) -> String {
    let var = |name: &str| vars.get(name).filter(|v| !v.is_null());
    let text = innermost(text, &EACH_OPEN, "{{/each}}", |name, body| {
        let items = match var(name) {
            Some(Value::Array(items)) => items.clone(),
            Some(Value::Object(map)) => map.values().cloned().collect(),
            _ => return String::new(),
        };
        let mut out = String::new();
        for (index, item) in items.iter().enumerate() {
            let mut row = body.to_owned();
            if let Value::Object(map) = item {
                for (key, value) in map {
                    row = row.replace(&format!("{{{{this.{key}}}}}"), &to_str(value));
                }
            } else {
                row = row.replace("{{this}}", &to_str(item));
            }
            out.push_str(&row.replace("{{@index}}", &index.to_string()));
        }
        out
    });
    let text = innermost(&text, &IF_OPEN, "{{/if}}", |name, body| {
        let (yes, no) = body.split_once("{{#else}}").unwrap_or((body, ""));
        match var(name) {
            Some(value) if truthy(Some(value)) && to_str(value) != "false" => yes.to_owned(),
            _ => no.to_owned(),
        }
    });
    SIMPLE_VAR
        .replace_all(&text, |caps: &Captures| match var(&caps[1]) {
            Some(value) if value.as_str() != Some("") => to_str(value),
            _ => caps.get(2).map_or_else(
                || caps[0].to_owned(),
                |fallback| fallback.as_str().to_owned(),
            ),
        })
        .into_owned()
}

/// Replace `open ... closing` sections holding no other opener, in up to 10 passes (the PHP regex
/// used a negative lookahead, which the `regex` crate lacks).
fn innermost(text: &str, open: &Regex, closing: &str, f: impl Fn(&str, &str) -> String) -> String {
    let mut text = text.to_owned();
    for _ in 0..10 {
        let mut out = String::new();
        let mut rest = text.as_str();
        let mut changed = false;
        while let Some(close) = rest.find(closing) {
            let Some(opener) = open.captures_iter(&rest[..close]).last() else {
                out.push_str(&rest[..close + closing.len()]);
                rest = &rest[close + closing.len()..];
                continue;
            };
            let whole = opener.get(0).expect("match");
            out.push_str(&rest[..whole.start()]);
            out.push_str(&f(&opener[1], &rest[whole.end()..close]));
            rest = &rest[close + closing.len()..];
            changed = true;
        }
        out.push_str(rest);
        text = out;
        if !changed {
            break;
        }
    }
    text
}

/// [`process`] every string in `props`, recursively.
#[must_use]
pub fn process_props(props: &Props, vars: &Value) -> Props {
    props
        .iter()
        .map(|(key, value)| (key.clone(), process_value(value, vars)))
        .collect()
}

fn process_value(value: &Value, vars: &Value) -> Value {
    match value {
        Value::String(text) => Value::String(process(text, vars)),
        Value::Object(map) => Value::Object(process_props(map, vars)),
        Value::Array(items) => {
            Value::Array(items.iter().map(|item| process_value(item, vars)).collect())
        }
        other => other.clone(),
    }
}

/// The blocks with [`process_props`] applied.
#[must_use]
pub fn process_blocks(blocks: &[Block], vars: &Value) -> Vec<Block> {
    blocks
        .iter()
        .map(|block| Block {
            props: process_props(&block.props, vars),
            ..block.clone()
        })
        .collect()
}

/// The variable names `text` uses (`{{x}}`, `{{x|y}}`, `{{#if x}}`, `{{#each x}}`), once each.
#[must_use]
pub fn extract_variables(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for re in [&*SIMPLE_VAR, &*IF_OPEN, &*EACH_OPEN] {
        for caps in re.captures_iter(text) {
            if !names.iter().any(|n| n == &caps[1]) {
                names.push(caps[1].to_owned());
            }
        }
    }
    names
}

/// The variables the blocks' props use.
#[must_use]
pub fn extract_block_variables(blocks: &[Block]) -> Vec<String> {
    let text: Vec<String> = blocks
        .iter()
        .map(|b| serde_json::to_string(&b.props).unwrap_or_default())
        .collect();
    extract_variables(&text.join(" "))
}

// ---- Plain text ----

static BR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>").expect("regex"));
static P_CLOSE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)</p>").expect("regex"));
static TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<!--[\s\S]*?-->|<[^>]*>").expect("regex"));
static ENTITY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"&(#[0-9]+|#[xX][0-9a-fA-F]+|[a-zA-Z]+);").expect("regex"));

pub(crate) fn strip_tags(html: &str) -> String {
    TAG.replace_all(html, "").into_owned()
}

fn strip_html(html: &str) -> String {
    let text = P_CLOSE
        .replace_all(&BR.replace_all(html, "\n"), "\n")
        .into_owned();
    decode_entities(strip_tags(&text).trim())
}

/// `html_entity_decode` for numeric entities and the common named ones.
fn decode_entities(text: &str) -> String {
    // ponytail: common named entities only; add a table if templates use others.
    ENTITY
        .replace_all(text, |caps: &Captures| {
            let name = &caps[1];
            let code =
                if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                    u32::from_str_radix(hex, 16).ok()
                } else if let Some(dec) = name.strip_prefix('#') {
                    dec.parse().ok()
                } else {
                    match name {
                        "amp" => Some(38),
                        "lt" => Some(60),
                        "gt" => Some(62),
                        "quot" => Some(34),
                        "apos" => Some(39),
                        "nbsp" => Some(160),
                        "copy" => Some(169),
                        "mdash" => Some(8212),
                        "ndash" => Some(8211),
                        "hellip" => Some(8230),
                        _ => None,
                    }
                };
            code.and_then(char::from_u32)
                .map_or_else(|| caps[0].to_owned(), String::from)
        })
        .into_owned()
}

fn join_filled(sep: &str, parts: &[String]) -> String {
    parts
        .iter()
        .filter(|p| truthy(Some(&Value::String((*p).clone()))))
        .cloned()
        .collect::<Vec<_>>()
        .join(sep)
}

/// The text version of the blocks, one paragraph per block.
#[must_use]
pub fn plaintext(blocks: &[Block]) -> String {
    blocks
        .iter()
        .map(block_text)
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[allow(clippy::too_many_lines)]
fn block_text(block: &Block) -> String {
    let p = &block.props;
    let s = |key: &str, fallback: &str| {
        p.get(key)
            .filter(|v| !v.is_null())
            .map_or_else(|| fallback.to_owned(), to_str)
    };
    let cta = || {
        if truthy(p.get("cta_text")) {
            format!("{}: {}", s("cta_text", ""), s("cta_url", ""))
        } else {
            String::new()
        }
    };
    let divider = "-".repeat(40);
    match block.kind.as_str() {
        "heading" => format!("{}\n{}", s("text", "").to_uppercase(), "=".repeat(40)),
        "paragraph" => strip_html(&s("html", "")),
        "button" => format!("{}: {}", s("text", "Link"), s("url", "")),
        "image" => format!("[Image: {}]", s("alt", "no description")),
        "divider" => divider,
        "hero" => join_filled("\n", &[s("title", ""), s("subtitle", ""), cta()]),
        "testimonial" => format!("\"{}\" \u{2014} {}", s("quote", ""), s("author", "")),
        "alert" => format!("[{}] {}", s("type", "INFO").to_uppercase(), s("text", "")),
        "footer" => {
            let unsubscribe = if truthy(p.get("unsubscribe_url")) {
                format!("Unsubscribe: {}", s("unsubscribe_url", ""))
            } else {
                String::new()
            };
            join_filled("\n", &[s("address", ""), unsubscribe, s("copyright", "")])
        }
        "list" => {
            let ordered = s("type", "unordered") == "ordered";
            as_list(p.get("items"))
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    let prefix = if ordered {
                        format!("{}.", i + 1)
                    } else {
                        s("bullet_char", "*")
                    };
                    let text = match item {
                        Value::Object(map) => map.get("text").map_or_else(String::new, to_str),
                        other => to_str(other),
                    };
                    format!("  {prefix} {text}")
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        "product-card" => {
            let price = if truthy(p.get("old_price")) {
                format!("From: {} -> {}", s("old_price", ""), s("price", ""))
            } else {
                s("price", "")
            };
            join_filled("\n", &[s("name", ""), price, s("description", ""), cta()])
        }
        "coupon" => {
            let code = if truthy(p.get("code")) {
                format!("Code: {}", s("code", ""))
            } else {
                String::new()
            };
            join_filled("\n", &[s("discount_text", ""), code, s("expires_text", "")])
        }
        "rating" => {
            let stars = usize::try_from(p.get("stars").map_or(5, to_int).max(0)).unwrap_or(0);
            let author = if truthy(p.get("author")) {
                format!("\u{2014} {}", s("author", ""))
            } else {
                String::new()
            };
            join_filled(
                "\n",
                &[format!("{}/5", "*".repeat(stars)), s("text", ""), author],
            )
        }
        "video-thumb" => format!(
            "[Video: {}]: {}",
            s("alt", "Watch video"),
            s("video_url", "")
        ),
        "data-table" => {
            let headers = as_list(p.get("headers"));
            if headers.is_empty() {
                return String::new();
            }
            let row = |cells: &[Value]| cells.iter().map(to_str).collect::<Vec<_>>().join(" | ");
            let mut lines = vec![row(&headers)];
            lines.push("-".repeat(lines[0].len()));
            for r in as_list(p.get("rows")) {
                lines.push(row(&as_list(Some(&r))));
            }
            lines.join("\n")
        }
        "countdown" => format!("{}: {}", s("label", "Countdown"), s("end_date", "")),
        "two-columns" => join_filled(
            "\n\n",
            &[
                strip_html(&s("left_content", "")),
                strip_html(&s("right_content", "")),
            ],
        ),
        "three-columns" => join_filled(
            "\n\n",
            &[
                strip_html(&s("col1_content", "")),
                strip_html(&s("col2_content", "")),
                strip_html(&s("col3_content", "")),
            ],
        ),
        "logo-grid" => "[Logos]".to_owned(),
        _ => String::new(),
    }
}

// ---- Themes ----

fn theme_mapping(kind: &str) -> &'static [(&'static str, &'static str)] {
    match kind {
        "button" => &[("bg_color", "button_bg"), ("text_color", "button_text")],
        "hero" => &[
            ("bg_color", "primary_color"),
            ("cta_bg_color", "button_bg"),
            ("cta_text_color", "button_text"),
        ],
        "heading" | "paragraph" => &[("color", "text_color")],
        "product-card" => &[("cta_bg_color", "button_bg")],
        "coupon" => &[("border_color", "accent_color")],
        "footer" => &[("text_color", "muted_color")],
        _ => &[],
    }
}

/// Map theme keys (`primary_color`, `button_bg`, `button_text`, `text_color`, `accent_color`,
/// `muted_color`, `font_family`) onto the blocks' props.
#[must_use]
pub fn apply_theme(blocks: &[Block], theme: &Props) -> Vec<Block> {
    let set = |key: &str| theme.get(key).filter(|v| !v.is_null());
    blocks
        .iter()
        .map(|block| {
            let mut block = block.clone();
            for (prop, key) in theme_mapping(&block.kind) {
                if let Some(value) = set(key) {
                    block.props.insert((*prop).to_owned(), value.clone());
                }
            }
            if let Some(font) = set("font_family")
                && ["heading", "paragraph", "button", "hero"].contains(&block.kind.as_str())
            {
                block.props.insert("font_family".to_owned(), font.clone());
            }
            block
        })
        .collect()
}

/// Replace `"@key"` setting values with `settings[key]` when it exists.
#[must_use]
pub fn resolve_references(settings: &Props) -> Props {
    settings
        .iter()
        .map(|(key, value)| {
            let resolved = value
                .as_str()
                .and_then(|s| s.strip_prefix('@'))
                .and_then(|reference| settings.get(reference))
                .filter(|v| !v.is_null())
                .unwrap_or(value);
            (key.clone(), resolved.clone())
        })
        .collect()
}

// ---- PHP-ish value helpers ----

/// Blade's `{{ }}`: `htmlspecialchars`.
pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
    out
}

/// A float as PHP prints it: `14.0` is `14`.
pub(crate) fn number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        #[allow(clippy::cast_possible_truncation)]
        let int = n as i64;
        int.to_string()
    } else {
        n.to_string()
    }
}

/// PHP's `(string)`: null and false are `""`, true is `"1"`, `14.0` is `"14"`.
pub(crate) fn to_str(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(b) => {
            if *b {
                "1".into()
            } else {
                String::new()
            }
        }
        Value::Number(n) => n
            .as_i64()
            .map_or_else(|| number(n.as_f64().unwrap_or_default()), |i| i.to_string()),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// PHP's numeric cast: the leading number of a string, 0 otherwise.
pub(crate) fn to_f64(value: &Value) -> f64 {
    match value {
        Value::Number(n) => n.as_f64().unwrap_or_default(),
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::String(s) => {
            let s = s.trim();
            let end = s
                .char_indices()
                .find(|&(i, c)| {
                    !(c.is_ascii_digit() || c == '.' || (i == 0 && (c == '-' || c == '+')))
                })
                .map_or(s.len(), |(i, _)| i);
            s[..end].parse().unwrap_or_default()
        }
        _ => 0.0,
    }
}

pub(crate) fn to_int(value: &Value) -> i64 {
    #[allow(clippy::cast_possible_truncation)]
    let int = to_f64(value) as i64;
    int
}

/// PHP truthiness: null, false, 0, `""`, `"0"` and empty arrays are false.
pub(crate) fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => !s.is_empty() && s != "0",
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

/// PHP's `(array)` for lists: an array's items, an object's values, a scalar as one item.
pub(crate) fn as_list(value: Option<&Value>) -> Vec<Value> {
    match value {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items.clone(),
        Some(Value::Object(map)) => map.values().cloned().collect(),
        Some(other) => vec![other.clone()],
    }
}
