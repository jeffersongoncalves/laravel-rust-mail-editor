//! Block-based email templates for Laravel for Rust.
//!
//! A template is a list of [`Block`]s (heading, paragraph, button, hero, columns, product card,
//! coupon, countdown...) stored as JSON and rendered into bulletproof email HTML (Outlook VML
//! buttons, dark mode, mobile media queries) plus a plain-text version, with `{{variables}}`,
//! `{{#if}}` and `{{#each}}`. Around it: a draft → review → approved workflow with edit locks,
//! versions, an activity log, A/B variants, themes and brand kits, JSON import/export, quality,
//! spam-score, accessibility and link checks, the preview and countdown-image routes and the
//! `mail-editor:make-template` and `mail-editor:release-locks` commands.

mod checks;
mod models;
mod render;

use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use laravel::config::{Config, Env};
use laravel::console::{Console, clap};
use laravel::container::Registrar;
use laravel::db::Json;
use laravel::foundation::ServiceProvider;
use laravel::http::{Request, Response};
use laravel::mail::Message;
use laravel::model::{create, update};
use laravel::str::Str;
use laravel::time::{Timestamp, civil, tz::TimeZone};
use serde_json::{Value, json};

pub use checks::{
    Check, Link, LinkResult, accessibility_check, check_links, contrast_ratio, extract_links,
    quality_check, spam_score,
};
pub use models::{
    EmailBrandKit, EmailTemplate, EmailTemplateActivity, EmailTemplateCategory,
    EmailTemplateNotification, EmailTemplateSchedule, EmailTemplateVariant, EmailTemplateVersion,
    EmailTheme, SavedEmailBlock,
};
pub use render::{
    Block, BlockType, Props, apply_theme, builtin_blocks, extract_block_variables,
    extract_variables, plaintext, process, process_blocks, process_props, resolve_references,
    validate,
};

// ---- Config and the editor ----

/// Package config.
#[derive(Debug, Clone)]
pub struct MailEditorConfig {
    /// `APP_URL`: prefixes the countdown image URL. Default `http://localhost`.
    pub app_url: String,
    /// Settings that `make_template` gives new templates.
    pub default_settings: Props,
    /// How long `lock` holds a template. Default 30 minutes.
    pub lock_timeout: Duration,
    /// Custom blocks, added after (or replacing) the built-in ones.
    pub blocks: Vec<BlockType>,
}

impl Default for MailEditorConfig {
    fn default() -> Self {
        let Value::Object(default_settings) = json!({
            "primary_color": "#378ADD",
            "bg_color": "#f8f9fa",
            "font_family": "Arial, sans-serif",
            "dark_bg_color": "#1a1a1a",
            "dark_text_color": "#e0e0e0",
        }) else {
            unreachable!()
        };
        Self {
            app_url: "http://localhost".into(),
            default_settings,
            lock_timeout: Duration::from_secs(30 * 60),
            blocks: Vec::new(),
        }
    }
}

/// Renders blocks with the built-in and custom block types. Usable without an app; inside one,
/// [`editor`] returns the registered one.
#[derive(Debug, Clone)]
pub struct MailEditor {
    config: MailEditorConfig,
    blocks: Vec<BlockType>,
}

impl Default for MailEditor {
    fn default() -> Self {
        Self::new(MailEditorConfig::default())
    }
}

impl MailEditor {
    #[must_use]
    pub fn new(config: MailEditorConfig) -> Self {
        let mut blocks = builtin_blocks();
        for block in &config.blocks {
            match blocks.iter_mut().find(|b| b.kind == block.kind) {
                Some(existing) => *existing = block.clone(),
                None => blocks.push(block.clone()),
            }
        }
        Self { config, blocks }
    }

    #[must_use]
    pub const fn config(&self) -> &MailEditorConfig {
        &self.config
    }

    /// A registered block type.
    #[must_use]
    pub fn block(&self, kind: &str) -> Option<&BlockType> {
        self.blocks.iter().find(|b| b.kind == kind)
    }

    /// The registered block types, in registration order.
    #[must_use]
    pub fn catalog(&self) -> &[BlockType] {
        &self.blocks
    }

    /// One block over its defaults; an unknown type renders `""`.
    ///
    /// # Errors
    ///
    /// When a view fails to render.
    pub fn render_block(&self, block: &Block) -> laravel::Result<String> {
        let Some(kind) = self.block(&block.kind) else {
            return Ok(String::new());
        };
        let mut props = kind.defaults.clone();
        props.extend(block.props.clone());
        if let Some(render) = kind.render {
            return Ok(render(&props));
        }
        let extras = render::prepare(&kind.kind, &props, &self.config.app_url);
        render::view(&kind.kind, &props, &extras)
    }

    fn body(&self, blocks: &[Block]) -> laravel::Result<(String, String)> {
        let mut parts = Vec::new();
        let mut queries: Vec<&str> = Vec::new();
        for block in blocks {
            if let Some(kind) = self.block(&block.kind)
                && !kind.media_queries.is_empty()
                && !queries.contains(&kind.media_queries.as_str())
            {
                queries.push(&kind.media_queries);
            }
            parts.push(self.render_block(block)?);
        }
        Ok((parts.join("\n"), queries.join("\n")))
    }

    /// The full email document (XHTML, MSO conditionals, dark mode, each block's media queries
    /// once). `@key` settings are resolved first.
    ///
    /// # Errors
    ///
    /// When a view fails to render.
    pub fn export(&self, blocks: &[Block], settings: &Props) -> laravel::Result<String> {
        let (content, media_queries) = self.body(blocks)?;
        render::view(
            "email-wrapper",
            &resolve_references(settings),
            &json!({ "content": content, "media_queries": media_queries }),
        )
    }

    /// The builder's preview frame for a mail client: `gmail`, `outlook`, `apple` or `mobile`.
    ///
    /// # Errors
    ///
    /// When a view fails to render.
    pub fn preview(
        &self,
        blocks: &[Block],
        settings: &Props,
        client: &str,
    ) -> laravel::Result<String> {
        let (content, media_queries) = self.body(blocks)?;
        render::view(
            "preview",
            settings,
            &json!({ "content": content, "media_queries": media_queries, "client": client }),
        )
    }
}

/// The registered editor (the default one outside an app or without the provider).
#[must_use]
pub fn editor() -> MailEditor {
    laravel::config::config()
        .get::<MailEditor>()
        .cloned()
        .unwrap_or_default()
}

// ---- Enums ----

macro_rules! string_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $value:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name { $($variant),+ }

        impl $name {
            pub const ALL: &[Self] = &[$(Self::$variant),+];

            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $value),+ }
            }
        }

        impl FromStr for $name {
            type Err = laravel::Error;

            fn from_str(value: &str) -> laravel::Result<Self> {
                match value {
                    $($value => Ok(Self::$variant),)+
                    other => Err(laravel::abort_with(
                        422,
                        format!("Unknown {} `{other}`.", stringify!($name)),
                    )),
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

string_enum!(
    /// The review state: draft → review → approved (or back to draft).
    TemplateStatus {
        Draft => "draft",
        Review => "review",
        Approved => "approved",
    }
);

string_enum!(
    TemplateCategory {
        Transactional => "transactional",
        Marketing => "marketing",
        Notification => "notification",
    }
);

string_enum!(
    /// What an [`EmailTemplateActivity`] records.
    ActivityAction {
        Created => "created",
        Updated => "updated",
        Approved => "approved",
        Rejected => "rejected",
        SubmittedForReview => "submitted_for_review",
        Exported => "exported",
        Locked => "locked",
        Unlocked => "unlocked",
        VersionCreated => "version_created",
        VersionRestored => "version_restored",
        TestSent => "test_sent",
        BrandKitApplied => "brand_kit_applied",
        ThemeApplied => "theme_applied",
        Imported => "imported",
    }
);

string_enum!(
    ScheduleStatus {
        Pending => "pending",
        Processing => "processing",
        Sent => "sent",
        Failed => "failed",
        Cancelled => "cancelled",
    }
);

impl TemplateStatus {
    /// The statuses this one may move to.
    #[must_use]
    pub const fn allowed_transitions(self) -> &'static [Self] {
        match self {
            Self::Draft => &[Self::Review],
            Self::Review => &[Self::Approved, Self::Draft],
            Self::Approved => &[Self::Draft],
        }
    }

    #[must_use]
    pub fn can_transition_to(self, target: Self) -> bool {
        self.allowed_transitions().contains(&target)
    }
}

// ---- Events (dispatched with laravel::event) ----

/// Dispatched by `submit_for_review`, `approve` and `reject_to_draft`.
#[derive(Debug, Clone)]
pub struct TemplateStatusChanged {
    pub template_id: i64,
    pub from: TemplateStatus,
    pub to: TemplateStatus,
}

/// Dispatched by `lock`.
#[derive(Debug, Clone)]
pub struct TemplateLocked {
    pub template_id: i64,
    pub locked_by: String,
}

/// Dispatched by `unlock`.
#[derive(Debug, Clone)]
pub struct TemplateUnlocked {
    pub template_id: i64,
}

/// Dispatched by `create_version`.
#[derive(Debug, Clone)]
pub struct VersionCreated {
    pub template_id: i64,
    pub version_id: i64,
    pub number: i32,
}

/// Dispatched by `restore_version`.
#[derive(Debug, Clone)]
pub struct VersionRestored {
    pub template_id: i64,
    pub version_id: i64,
}

// ---- Templates ----

fn optional(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

fn not_found(what: &str) -> laravel::Error {
    laravel::abort_with(404, format!("{what} not found."))
}

impl EmailTemplate {
    /// A template that isn't soft-deleted.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn find_by_slug(slug: &str) -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::slug.eq(slug) & Self::deleted_at.is_null())
            .first()
            .await
    }

    /// The status column as a [`TemplateStatus`] (draft when unknown).
    #[must_use]
    pub fn current_status(&self) -> TemplateStatus {
        self.status.parse().unwrap_or(TemplateStatus::Draft)
    }

    /// The settings (empty when NULL).
    #[must_use]
    pub fn settings_props(&self) -> Props {
        self.settings
            .as_ref()
            .map(|s| s.0.clone())
            .unwrap_or_default()
    }

    /// The email HTML with the variables applied to every block.
    ///
    /// # Errors
    ///
    /// When a view fails to render.
    pub fn render(&self, vars: &Value) -> laravel::Result<String> {
        editor().export(
            &process_blocks(&self.blocks.0, vars),
            &self.settings_props(),
        )
    }

    /// Record an action on the template.
    ///
    /// # Errors
    ///
    /// When the insert fails.
    pub async fn log_activity(
        &self,
        action: ActivityAction,
        by: &str,
        metadata: Option<Value>,
    ) -> laravel::Result<EmailTemplateActivity> {
        create!(EmailTemplateActivity {
            template_id: self.id,
            action: action.as_str().to_owned(),
            performed_by: optional(by),
            metadata: metadata.map(Json),
        })
        .await
    }

    /// The activity, oldest first.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn activities(&self) -> laravel::Result<Vec<EmailTemplateActivity>> {
        EmailTemplateActivity::query()
            .filter(EmailTemplateActivity::template_id.eq(self.id))
            .order_by(EmailTemplateActivity::id.asc())
            .get()
            .await
    }

    /// The versions, oldest first.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn versions(&self) -> laravel::Result<Vec<EmailTemplateVersion>> {
        EmailTemplateVersion::query()
            .filter(EmailTemplateVersion::template_id.eq(self.id))
            .order_by(EmailTemplateVersion::version_number.asc())
            .get()
            .await
    }

    /// The A/B variants, by id.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn variants(&self) -> laravel::Result<Vec<EmailTemplateVariant>> {
        EmailTemplateVariant::query()
            .filter(EmailTemplateVariant::template_id.eq(self.id))
            .order_by(EmailTemplateVariant::id.asc())
            .get()
            .await
    }

    /// Snapshot blocks, settings, subject and preheader as the next version number.
    ///
    /// # Errors
    ///
    /// When a query or a listener fails.
    pub async fn create_version(
        &self,
        reason: &str,
        created_by: &str,
    ) -> laravel::Result<EmailTemplateVersion> {
        let latest = self
            .versions()
            .await?
            .last()
            .map_or(0, |v| v.version_number);
        let version = create!(EmailTemplateVersion {
            template_id: self.id,
            version_number: latest + 1,
            blocks: self.blocks.clone(),
            settings: self.settings.clone(),
            subject: self.subject.clone(),
            preheader: self.preheader.clone(),
            reason: optional(reason),
            created_by: optional(created_by),
        })
        .await?;
        laravel::event::dispatch(VersionCreated {
            template_id: self.id,
            version_id: version.id,
            number: version.version_number,
        })
        .await?;
        Ok(version)
    }

    /// Copy one of the template's versions back onto it.
    ///
    /// # Errors
    ///
    /// `404` when the version isn't this template's; otherwise when a write or listener fails.
    pub async fn restore_version(&mut self, version_id: i64) -> laravel::Result<()> {
        let version = EmailTemplateVersion::query()
            .filter(
                EmailTemplateVersion::template_id.eq(self.id)
                    & EmailTemplateVersion::id.eq(version_id),
            )
            .first()
            .await?
            .ok_or_else(|| not_found("Version"))?;
        update!(self {
            blocks: version.blocks.clone(),
            settings: version.settings.clone(),
            subject: version.subject.clone(),
            preheader: version.preheader.clone(),
        })
        .await?;
        laravel::event::dispatch(VersionRestored {
            template_id: self.id,
            version_id,
        })
        .await
    }

    async fn transition_to(&mut self, target: TemplateStatus) -> laravel::Result<()> {
        let from = self.current_status();
        if !from.can_transition_to(target) {
            return Err(laravel::abort_with(
                422,
                format!("Cannot transition from '{from}' to '{target}'."),
            ));
        }
        update!(self {
            status: target.as_str().to_owned()
        })
        .await?;
        laravel::event::dispatch(TemplateStatusChanged {
            template_id: self.id,
            from,
            to: target,
        })
        .await
    }

    /// Draft → review, logged.
    ///
    /// # Errors
    ///
    /// `422` for another status; otherwise when a write or listener fails.
    pub async fn submit_for_review(&mut self, by: &str) -> laravel::Result<()> {
        self.transition_to(TemplateStatus::Review).await?;
        self.log_activity(ActivityAction::SubmittedForReview, by, None)
            .await?;
        Ok(())
    }

    /// Review → approved, recording who and when, logged.
    ///
    /// # Errors
    ///
    /// `422` for another status; otherwise when a write or listener fails.
    pub async fn approve(&mut self, by: &str) -> laravel::Result<()> {
        self.transition_to(TemplateStatus::Approved).await?;
        update!(self {
            approved_by: optional(by),
            approved_at: Some(Timestamp::now()),
        })
        .await?;
        self.log_activity(ActivityAction::Approved, by, None)
            .await?;
        Ok(())
    }

    /// Back to draft, clearing the approval, logged.
    ///
    /// # Errors
    ///
    /// `422` from draft; otherwise when a write or listener fails.
    pub async fn reject_to_draft(&mut self, by: &str) -> laravel::Result<()> {
        self.transition_to(TemplateStatus::Draft).await?;
        update!(self {
            approved_by: None,
            approved_at: None,
        })
        .await?;
        self.log_activity(ActivityAction::Rejected, by, None)
            .await?;
        Ok(())
    }

    /// Hold the template for `by` during the lock timeout.
    ///
    /// # Errors
    ///
    /// When the write or a listener fails.
    pub async fn lock(&mut self, by: &str) -> laravel::Result<()> {
        let now = Timestamp::now();
        update!(self {
            locked_by: optional(by),
            locked_at: Some(now),
            lock_expires_at: Some(now + editor().config.lock_timeout),
        })
        .await?;
        laravel::event::dispatch(TemplateLocked {
            template_id: self.id,
            locked_by: by.to_owned(),
        })
        .await
    }

    /// Release the lock.
    ///
    /// # Errors
    ///
    /// When the write or a listener fails.
    pub async fn unlock(&mut self) -> laravel::Result<()> {
        update!(self {
            locked_by: None,
            locked_at: None,
            lock_expires_at: None,
        })
        .await?;
        laravel::event::dispatch(TemplateUnlocked {
            template_id: self.id,
        })
        .await
    }

    #[must_use]
    pub fn is_lock_expired(&self) -> bool {
        self.lock_expires_at.is_some_and(|at| at < Timestamp::now())
    }

    /// A live lock held by someone other than `user`; an expired lock is released first.
    ///
    /// # Errors
    ///
    /// When releasing an expired lock fails.
    pub async fn is_locked_by_other(&mut self, user: &str) -> laravel::Result<bool> {
        let Some(holder) = self.locked_by.clone().filter(|h| !h.is_empty()) else {
            return Ok(false);
        };
        if self.is_lock_expired() {
            self.unlock().await?;
            return Ok(false);
        }
        Ok(holder != user)
    }

    /// Not approved and not locked by someone else.
    ///
    /// # Errors
    ///
    /// When releasing an expired lock fails.
    pub async fn is_editable(&mut self, user: &str) -> laravel::Result<bool> {
        if self.current_status() == TemplateStatus::Approved {
            return Ok(false);
        }
        Ok(!self.is_locked_by_other(user).await?)
    }

    /// The template as portable data (`format`, `version`, `exported_at`, `template`).
    #[must_use]
    pub fn export(&self) -> Value {
        json!({
            "format": EXPORT_FORMAT,
            "version": "1.0",
            "exported_at": Timestamp::now().to_string(),
            "template": {
                "name": self.name,
                "subject": self.subject,
                "preheader": self.preheader,
                "category": self.category,
                "blocks": self.blocks.0,
                "settings": self.settings_props(),
            },
        })
    }

    /// [`export`](Self::export) as JSON indented with four spaces.
    #[must_use]
    pub fn export_json(&self) -> String {
        let mut out = Vec::new();
        let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
        let mut serializer = serde_json::Serializer::with_formatter(&mut out, formatter);
        serde::Serialize::serialize(&self.export(), &mut serializer)
            .expect("JSON values serialize");
        String::from_utf8(out).expect("JSON is UTF-8")
    }
}

impl EmailTemplateVariant {
    /// The variant's email HTML with the variables applied.
    ///
    /// # Errors
    ///
    /// When a view fails to render.
    pub fn render(&self, vars: &Value) -> laravel::Result<String> {
        let settings = self
            .settings
            .as_ref()
            .map(|s| s.0.clone())
            .unwrap_or_default();
        editor().export(&process_blocks(&self.blocks.0, vars), &settings)
    }
}

/// The template `slug` rendered with `vars` (a JSON object) into a mail [`Message`]: subject,
/// HTML and text version, ready for `laravel::mail::to(..).send(..)` or `.queue(..)`.
///
/// # Errors
///
/// `404` for an unknown slug; otherwise when the query or a view fails.
pub async fn mail(slug: &str, vars: &Value) -> laravel::Result<Message> {
    let template = EmailTemplate::find_by_slug(slug)
        .await?
        .ok_or_else(|| not_found("Template"))?;
    let blocks = process_blocks(&template.blocks.0, vars);
    let html = editor().export(&blocks, &template.settings_props())?;
    let subject = if template.subject.is_empty() {
        slug
    } else {
        &template.subject
    };
    Ok(Message::new()
        .subject(process(subject, vars))
        .html(html)
        .text(plaintext(&blocks)))
}

/// Clear every lock past its expiry; returns how many there were.
///
/// # Errors
///
/// When the update fails.
pub async fn release_expired_locks() -> laravel::Result<u64> {
    EmailTemplate::query()
        .filter(
            EmailTemplate::locked_by.is_not_null()
                & EmailTemplate::lock_expires_at.is_not_null()
                & EmailTemplate::lock_expires_at.lt(Timestamp::now()),
        )
        .update()
        .locked_by(None::<String>)
        .locked_at(None::<Timestamp>)
        .lock_expires_at(None::<Timestamp>)
        .await
}

// ---- A/B variants ----

/// Pick deterministically what `user_id` receives: `crc32(user_id + slug) % 100` against the
/// variants' cumulative send percentages, by id. `None` means the template itself.
///
/// # Errors
///
/// `404` for an unknown slug; otherwise when a query fails.
pub async fn select_variant(
    slug: &str,
    user_id: &str,
) -> laravel::Result<(EmailTemplate, Option<EmailTemplateVariant>)> {
    let template = EmailTemplate::find_by_slug(slug)
        .await?
        .ok_or_else(|| not_found("Template"))?;
    let hash = i32::try_from(crc32fast::hash(format!("{user_id}{slug}").as_bytes()) % 100)
        .unwrap_or_default();
    let mut cumulative = 0;
    for variant in template.variants().await? {
        cumulative += variant.send_percentage;
        if hash < cumulative {
            return Ok((template, Some(variant)));
        }
    }
    Ok((template, None))
}

/// The template's variants add up to 100% or less.
///
/// # Errors
///
/// When the query fails.
pub async fn valid_percentages(template: &EmailTemplate) -> laravel::Result<bool> {
    let total: i32 = template
        .variants()
        .await?
        .iter()
        .map(|v| v.send_percentage)
        .sum();
    Ok(total <= 100)
}

// ---- Import / export ----

/// The `format` of exported JSON.
pub const EXPORT_FORMAT: &str = "mail-editor";
/// filament-mail-editor's format, still importable.
pub const LEGACY_EXPORT_FORMAT: &str = "filament-mail-editor";

fn block_id() -> String {
    format!("b_{}", laravel::str::random(7))
}

/// Create an inactive template from exported JSON: unknown block types are dropped, block ids
/// regenerated and a taken name gets ` (import N)`.
///
/// # Errors
///
/// `422` for invalid JSON, another format or missing `template`/`blocks`; otherwise when a query
/// fails.
pub async fn import_json(data: &str) -> laravel::Result<EmailTemplate> {
    let invalid = |message: &str| laravel::abort_with(422, message.to_owned());
    let data: Value =
        serde_json::from_str(data).map_err(|e| invalid(&format!("Invalid JSON: {e}")))?;
    let format = data["format"].as_str().unwrap_or_default();
    if format != EXPORT_FORMAT && format != LEGACY_EXPORT_FORMAT {
        return Err(invalid(&format!(
            "Invalid import format. Expected \"{EXPORT_FORMAT}\"."
        )));
    }
    let Some(input) = data.get("template").filter(|t| t.is_object()) else {
        return Err(invalid("Missing \"template\" key in import data."));
    };
    let Some(raw_blocks) = input["blocks"].as_array() else {
        return Err(invalid("Missing or invalid \"blocks\" in template data."));
    };
    let editor = editor();
    let blocks: Vec<Block> = raw_blocks
        .iter()
        .filter_map(|raw| serde_json::from_value::<Block>(raw.clone()).ok())
        .filter(|block| editor.block(&block.kind).is_some())
        .map(|block| Block {
            id: block_id(),
            ..block
        })
        .collect();
    let base = input["name"]
        .as_str()
        .unwrap_or("Imported Template")
        .to_owned();
    let mut name = base.clone();
    let mut counter = 1;
    while EmailTemplate::query()
        .filter(EmailTemplate::name.eq(name.clone()) & EmailTemplate::deleted_at.is_null())
        .exists()
        .await?
    {
        name = format!("{base} (import {counter})");
        counter += 1;
    }
    let settings = input["settings"].as_object().cloned().unwrap_or_default();
    create!(EmailTemplate {
        slug: format!("{}-{}", name.slug(), laravel::str::random(5)),
        name,
        subject: input["subject"].as_str().unwrap_or_default().to_owned(),
        preheader: input["preheader"].as_str().map(str::to_owned),
        blocks: Json(blocks),
        settings: Some(Json(settings)),
        category: Some(
            input["category"]
                .as_str()
                .unwrap_or("transactional")
                .to_owned()
        ),
        is_active: false,
    })
    .await
}

// ---- Commands ----

/// Create an active template named `name` with the starter blocks (preheader, header, hero,
/// paragraph, footer) and the default settings.
///
/// # Errors
///
/// `422` when the slug is taken; otherwise when a query fails.
pub async fn make_template(
    name: &str,
    category: TemplateCategory,
) -> laravel::Result<EmailTemplate> {
    let slug = name.slug();
    if EmailTemplate::query()
        .filter(EmailTemplate::slug.eq(slug.clone()))
        .exists()
        .await?
    {
        return Err(laravel::abort_with(
            422,
            format!("Template with slug '{slug}' already exists."),
        ));
    }
    let cta = if category == TemplateCategory::Marketing {
        "Learn More"
    } else {
        ""
    };
    let year = Timestamp::now().to_zoned_datetime(TimeZone::UTC).year();
    let block = |kind: &str, props: Value| Block {
        id: block_id(),
        ..Block::new(kind, props)
    };
    let blocks = vec![
        block("preheader", json!({ "text": "" })),
        block(
            "header",
            json!({ "logo_src": "", "logo_alt": name, "bg_color": "#1A3A5C", "align": "center" }),
        ),
        block(
            "hero",
            json!({ "title": name, "subtitle": "", "bg_color": "#185FA5", "cta_text": cta, "cta_url": "", "align": "center" }),
        ),
        block(
            "paragraph",
            json!({ "html": "<p>Your content here...</p>", "color": "#555555", "font_size": 14 }),
        ),
        block(
            "footer",
            json!({
                "address": "{{company_address}}",
                "unsubscribe_url": "{{unsubscribe_url}}",
                "unsubscribe_text": "Unsubscribe",
                "copyright": format!("\u{a9} {year} {{{{company_name}}}}"),
                "bg_color": "#f8f9fa",
                "text_color": "#999999",
                "font_size": 11,
            }),
        ),
    ];
    create!(EmailTemplate {
        name: name.to_owned(),
        slug,
        subject: name.to_owned(),
        preheader: Some(String::new()),
        blocks: Json(blocks),
        settings: Some(Json(editor().config.default_settings)),
        category: Some(category.as_str().to_owned()),
        is_active: true,
    })
    .await
}

/// `mail-editor:make-template [--category=transactional] <name>`.
#[derive(clap::Parser)]
#[command(
    name = "mail-editor:make-template",
    about = "Create a new email template with default blocks"
)]
pub struct MakeTemplateCommand {
    /// The template name.
    #[arg(required = true, num_args = 1..)]
    name: Vec<String>,
    /// transactional, marketing or notification.
    #[arg(long, default_value = "transactional")]
    category: String,
}

#[laravel::console::command]
impl MakeTemplateCommand {
    async fn handle(self, console: &mut Console) -> laravel::Result<()> {
        let name = self.name.join(" ");
        let template = make_template(&name, self.category.parse()?).await?;
        console.line(format!(
            "Template '{name}' created successfully (ID: {}).",
            template.id
        ));
        Ok(())
    }
}

/// `mail-editor:release-locks`.
#[derive(clap::Parser)]
#[command(
    name = "mail-editor:release-locks",
    about = "Release expired template locks"
)]
pub struct ReleaseLocksCommand;

#[laravel::console::command]
impl ReleaseLocksCommand {
    async fn handle(self, console: &mut Console) -> laravel::Result<()> {
        let released = release_expired_locks().await?;
        console.line(format!("Released {released} expired lock(s)."));
        Ok(())
    }
}

// ---- Routes ----

fn query(request: &Request) -> HashMap<String, String> {
    url::form_urlencoded::parse(request.uri().query().unwrap_or_default().as_bytes())
        .into_owned()
        .collect()
}

/// `GET /mail-editor/preview?blocks=[...]&settings={...}&client=gmail`: the builder's preview
/// frame. Invalid JSON previews nothing.
///
/// # Errors
///
/// When a view fails to render.
pub async fn preview(request: Request) -> laravel::Result<Response> {
    let query = query(&request);
    let get = |key: &str, fallback: &'static str| query.get(key).map_or(fallback, String::as_str);
    let blocks: Vec<Block> = serde_json::from_str(get("blocks", "[]")).unwrap_or_default();
    let settings: Props = serde_json::from_str(get("settings", "{}")).unwrap_or_default();
    let html = editor().preview(&blocks, &settings, get("client", "gmail"))?;
    Ok(Response::new(html).with_headers([("content-type", "text/html; charset=utf-8")]))
}

/// `GET /mail-editor/countdown?end=&tz=&style=&w=&h=&expired=`: a PNG showing `Xd HHh MMm SSs`
/// until `end` (in `tz`), or the expired text. Width is capped at 800, height at 200.
///
/// # Errors
///
/// When the PNG can't be encoded.
pub async fn countdown(request: Request) -> laravel::Result<Response> {
    let query = query(&request);
    let get = |key: &str, fallback: &'static str| query.get(key).map_or(fallback, String::as_str);
    let zone = get("tz", "America/Sao_Paulo");
    let zone = if TimeZone::get(zone).is_ok() {
        zone
    } else {
        "UTC"
    };
    let size = |key: &str, fallback: &'static str, max: u32| {
        get(key, fallback)
            .trim()
            .parse::<i64>()
            .unwrap_or(0)
            .clamp(1, i64::from(max))
    };
    let (width, height) = (size("w", "500", 800), size("h", "80", 200));
    let now = Timestamp::now();
    let (text, expired) = match parse_end(get("end", ""), zone).filter(|end| *end > now) {
        Some(end) => {
            let left = end.as_second() - now.as_second();
            (
                format!(
                    "{}d {:02}h {:02}m {:02}s",
                    left / 86_400,
                    left % 86_400 / 3600,
                    left % 3600 / 60,
                    left % 60
                ),
                false,
            )
        }
        None => (get("expired", "Offer expired").to_owned(), true),
    };
    let png = countdown_image(
        &text,
        u32::try_from(width).unwrap_or(500),
        u32::try_from(height).unwrap_or(80),
        get("style", "default"),
        expired,
    )?;
    Ok(Response::new(png).with_headers([
        ("content-type", "image/png"),
        ("cache-control", "no-cache, no-store, must-revalidate"),
        ("pragma", "no-cache"),
    ]))
}

fn parse_end(text: &str, zone: &str) -> Option<Timestamp> {
    if let Ok(at) = text.parse::<Timestamp>() {
        return Some(at);
    }
    if let Ok(at) = text.parse::<civil::DateTime>() {
        return at.in_tz(zone).ok().map(|z| z.timestamp());
    }
    let date = text.parse::<civil::Date>().ok()?;
    date.in_tz(zone).ok().map(|z| z.timestamp())
}

/// `text` centered on a `width` x `height` PNG; `style` is `default`, `dark` or `minimal` and
/// `expired` switches to the accent color.
///
/// # Errors
///
/// When the PNG can't be encoded.
pub fn countdown_image(
    text: &str,
    width: u32,
    height: u32,
    style: &str,
    expired: bool,
) -> laravel::Result<Vec<u8>> {
    let (bg, ink, accent): ([u8; 3], [u8; 3], [u8; 3]) = match style {
        "dark" => ([30, 30, 30], [255, 255, 255], [239, 159, 39]),
        "minimal" => ([255, 255, 255], [51, 51, 51], [100, 100, 100]),
        _ => ([55, 138, 221], [255, 255, 255], [255, 243, 205]),
    };
    let ink = if expired { accent } else { ink };
    let (w, h) = (width as usize, height as usize);
    let mut pixels: Vec<u8> = bg.repeat(w * h);
    // ponytail: 8x8 bitmap font scaled up (GD's built-in font in PHP); a TTF needs a font file.
    let glyphs: Vec<[u8; 8]> = text
        .chars()
        .map(|c| {
            font8x8::legacy::BASIC_LEGACY
                .get(c as usize)
                .copied()
                .unwrap_or([0; 8])
        })
        .collect();
    let mut scale = (h / 32).clamp(1, 4);
    while scale > 1 && glyphs.len() * 8 * scale > w {
        scale -= 1;
    }
    let left = w.saturating_sub(glyphs.len() * 8 * scale) / 2;
    let top = h.saturating_sub(8 * scale) / 2;
    for (i, glyph) in glyphs.iter().enumerate() {
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..8 {
                if bits >> col & 1 == 0 {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        let x = left + (i * 8 + col) * scale + dx;
                        let y = top + row * scale + dy;
                        if x < w && y < h {
                            let at = (y * w + x) * 3;
                            pixels[at..at + 3].copy_from_slice(&ink);
                        }
                    }
                }
            }
        }
    }
    let failed = |e: png::EncodingError| laravel::Error::msg(format!("countdown PNG: {e}"));
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(failed)?;
    writer.write_image_data(&pixels).map_err(failed)?;
    writer.finish().map_err(failed)?;
    Ok(out)
}

// ---- Provider ----

/// Registers the migration for the ten tables, `GET /mail-editor/preview` and
/// `/mail-editor/countdown` in the `web` group and the two commands.
#[derive(Debug, Clone, Default)]
pub struct MailEditorServiceProvider {
    config: MailEditorConfig,
}

impl MailEditorServiceProvider {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A custom block (replaces the built-in one of the same type).
    #[must_use]
    pub fn block(mut self, block: BlockType) -> Self {
        self.config.blocks.push(block);
        self
    }

    #[must_use]
    pub const fn lock_timeout(mut self, timeout: Duration) -> Self {
        self.config.lock_timeout = timeout;
        self
    }

    /// Settings for templates made by `make_template`.
    #[must_use]
    pub fn default_settings(mut self, settings: Props) -> Self {
        self.config.default_settings = settings;
        self
    }
}

impl ServiceProvider for MailEditorServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        let mut settings = self.config.clone();
        if let Some(url) = env.get::<String>("APP_URL").filter(|u| !u.is_empty()) {
            settings.app_url = url;
        }
        config.set(MailEditor::new(settings));
    }

    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());
        app.commands().add::<MakeTemplateCommand>();
        app.commands().add::<ReleaseLocksCommand>();
        app.routing().web(|route| {
            route.get("/mail-editor/preview", preview);
            route.get("/mail-editor/countdown", countdown);
        });
    }
}

laravel::db::migrations!(fn migrations = "database/migrations");
