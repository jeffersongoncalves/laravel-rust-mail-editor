![Laravel Rust Mail Editor](banners/laravel-rust-mail-editor.png)

# Laravel Rust Mail Editor

[![Release](https://img.shields.io/github/v/release/jeffersongoncalves/laravel-rust-mail-editor?style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-mail-editor/releases)
[![Tests](https://img.shields.io/github/actions/workflow/status/jeffersongoncalves/laravel-rust-mail-editor/tests.yml?branch=main&label=tests&style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-mail-editor/actions/workflows/tests.yml)
[![License](https://img.shields.io/github/license/jeffersongoncalves/laravel-rust-mail-editor?style=flat-square)](LICENSE.md)

Block-based email templates for [Laravel for Rust](https://laravel.com/rust). A template is a list of JSON blocks (22 built in: heading, paragraph, button, hero, columns, product card, coupon, countdown, rating, footer...) rendered into bulletproof email HTML (Outlook VML buttons, dark mode, mobile media queries) and a plain-text version, with `{{variables}}`, `{{#if}}` and `{{#each}}`. Around it: a draft → review → approved workflow with edit locks, versions, an activity log, A/B variants, themes and brand kits, JSON import/export, and quality, spam-score, accessibility and link checks.

Rust port of [jeffersongoncalves/laravel-mail-editor](https://github.com/jeffersongoncalves/laravel-mail-editor).

> Laravel for Rust is in beta (0.x). This crate follows it and may break with it until 1.0.

## Installation

```toml
[dependencies]
laravel-rust-mail-editor = { git = "https://github.com/jeffersongoncalves/laravel-rust-mail-editor" }
```

```rust
use laravel_rust_mail_editor::MailEditorServiceProvider;

providers.add(MailEditorServiceProvider::new()); // 10 tables, routes, commands
// .block(BlockType::new("promo", "Promo", json!({"text": ""}), render_promo))  custom (or replacing) block
// .lock_timeout(Duration::from_secs(15 * 60))
// .default_settings(props)
```

| Env | Default | |
|---|---|---|
| `APP_URL` | `http://localhost` | Prefixes the countdown image URL in emails |

## Usage

```rust
use laravel_rust_mail_editor::{self as editor, EmailTemplate};
use serde_json::json;

// Send a stored template: subject, HTML and text with the variables applied.
let message = editor::mail("welcome", &json!({ "name": "Taylor" })).await?;
laravel::mail::to("taylor@example.com").send(message).await?;

// Render blocks directly.
let blocks = vec![editor::Block::new("heading", json!({ "text": "Hi {{name}}" }))];
let html = editor::editor().export(&editor::process_blocks(&blocks, &vars), &settings)?;
let text = editor::plaintext(&blocks);

// Workflow, locks, versions (the user name is passed in).
let mut tpl = EmailTemplate::find_by_slug("welcome").await?.unwrap();
tpl.submit_for_review("bob").await?;
tpl.approve("ann").await?;            // 422 from any status but review
tpl.lock("ann").await?;
tpl.is_editable("bob").await?;        // false: approved, or locked by someone else
let version = tpl.create_version("before redesign", "ann").await?;
tpl.restore_version(version.id).await?;

// Import / export, A/B variants.
let json = tpl.export_json();
let copy = editor::import_json(&json).await?;      // inactive, "Welcome (import 1)"
let (tpl, variant) = editor::select_variant("welcome", "user-42").await?; // crc32(user + slug) % 100

// Checks.
editor::quality_check(&tpl.subject, &tpl.blocks.0);
editor::spam_score(&tpl.subject, &tpl.blocks.0);    // (100 minus deductions, checks)
editor::accessibility_check(&tpl.blocks.0);         // WCAG criteria
editor::check_links(&tpl.blocks.0).await;          // HEAD, GET on 405
```

Variables: `{{name}}`, `{{name|fallback}}`, `{{#if x}}...{{#else}}...{{/if}}`, `{{#each items}}{{this.name}} {{@index}}{{/each}}`. Unknown variables stay as written. Settings may reference each other with `@key` (`"dark_bg_color": "@bg_color"`). Themes and brand kits (`EmailTheme`, `EmailBrandKit`) give props for `apply_theme`.

Events (`laravel::event`): `TemplateStatusChanged`, `TemplateLocked`, `TemplateUnlocked`, `VersionCreated`, `VersionRestored`.

### Routes and commands

| | |
|---|---|
| `GET /mail-editor/preview?blocks=[...]&settings={...}&client=gmail` | Preview frame (`gmail`, `outlook`, `apple`, `mobile`) |
| `GET /mail-editor/countdown?end=2030-12-31T23:59:59&tz=America/Sao_Paulo&style=default&w=500&h=80&expired=...` | Countdown PNG (`default`, `dark`, `minimal`; w ≤ 800, h ≤ 200) |
| `mail-editor:make-template [--category=transactional] <name>` | Template with starter blocks |
| `mail-editor:release-locks` | Clear expired locks (schedule it) |

## Errors and differences

Every async function returns `laravel::Result`: `404` for an unknown template or version, `422` for an invalid status transition, a taken slug or invalid import data. Differences from the PHP package:

- No CSS inliner (styles are already inline in the blocks), no `Mail::template` macro (`mail()` returns a `Message`), no queued link-check job, no model factories; table names are fixed.
- The Filament UI parts (enum labels/icons/colors, translations, the create/update/export/test-sent events, the variant selector) are not ported.
- Workflow methods take the user name instead of reading the authenticated user.
- The countdown image uses an 8x8 bitmap font scaled up instead of GD's built-in font.
- Fixes: heading `h2` renders `h2`, testimonial falls back to `author`/`role`, the link checker reads `video_url`.

## Testing

```bash
cargo test
```

On Windows, run the database tests in Docker (`rust:1`); SQLite paths on `D:\` trip the test database.

## License

The MIT License (MIT). See [LICENSE](LICENSE.md).
