use laravel::config::Env;
use laravel::db::Json;
use laravel::http::client::{self, Request};
use laravel::mail::{self, Message};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_mail_editor::{
    ActivityAction, Block, Check, EmailTemplate, EmailTemplateVariant, MailEditor,
    MailEditorConfig, MailEditorServiceProvider, TemplateStatus, TemplateStatusChanged,
    accessibility_check, apply_theme, check_links, contrast_ratio, countdown_image, extract_links,
    extract_variables, import_json, plaintext, process, quality_check, select_variant, spam_score,
    valid_percentages, validate,
};
use serde_json::{Value, json};
use std::collections::HashMap;

fn app(name: &str) -> Application {
    Application::configure()
        .replace_env(Env::from_iter([
            ("APP_ENV", "testing".to_owned()),
            (
                "APP_KEY",
                "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".to_owned(),
            ),
            ("APP_URL", "https://app.example.com".to_owned()),
            ("DB_CONNECTION", "primary".to_owned()),
            (
                "DATABASE_URL",
                format!("sqlite://target/mail-editor-{name}.sqlite?mode=rwc"),
            ),
        ]))
        .with_providers(|providers| {
            providers.add(MailEditorServiceProvider::new());
        })
        .refresh_database()
        .create()
}

fn contains(text: &str, wanted: &[&str]) {
    for want in wanted {
        assert!(text.contains(want), "missing {want:?}");
    }
}

fn statuses(checks: &[Check]) -> HashMap<String, String> {
    checks
        .iter()
        .map(|c| (c.label.clone(), c.status.clone()))
        .collect()
}

#[test]
fn variables() {
    let vars = json!({
        "name": "John", "premium": false, "vip": "yes",
        "products": [{"name": "Widget", "price": "9.99"}, {"name": "Gadget", "price": "19.99"}],
        "items": ["a", "b"],
    });
    for (input, want) in [
        ("Hello {{name}}!", "Hello John!"),
        ("Hello {{guest|Visitor}}!", "Hello Visitor!"),
        ("Hello {{name|Visitor}}!", "Hello John!"),
        ("Hello {{missing}}!", "Hello {{missing}}!"),
        ("{{#if premium}}VIP{{#else}}Free{{/if}}", "Free"),
        ("{{#if vip}}{{#if name}}in{{/if}}{{/if}}", "in"),
        (
            "{{#each products}}{{this.name}}: ${{this.price}} {{/each}}",
            "Widget: $9.99 Gadget: $19.99 ",
        ),
        ("{{#each items}}{{@index}}-{{this}} {{/each}}", "0-a 1-b "),
        ("{{#each name}}x{{/each}}", ""),
    ] {
        assert_eq!(process(input, &vars), want, "{input}");
    }
    assert_eq!(
        extract_variables(
            "{{name}} {{#if premium}}{{plan}}{{/if}} {{#each items}}{{this}}{{/each}} {{email|x}}"
        ),
        ["name", "plan", "this", "email", "premium", "items"]
    );
}

fn sample_blocks() -> Vec<Block> {
    vec![
        Block::new("preheader", json!({"text": "Hidden <preview>"})),
        Block::new(
            "heading",
            json!({"text": "First & <Heading>", "level": "h3"}),
        ),
        Block::new("paragraph", json!({"html": "<b>Bold</b> text<br>next"})),
        Block::new(
            "button",
            json!({"text": "Click Me", "url": "https://example.com", "width": "full"}),
        ),
        Block::new("nonexistent", json!({"text": "Should be ignored"})),
        Block::new(
            "two-columns",
            json!({"left_content": "L", "right_content": "R", "ratio": "70-30"}),
        ),
        Block::new(
            "two-columns",
            json!({"left_content": "L2", "right_content": "R2"}),
        ),
        Block::new(
            "list",
            json!({"items": ["One", {"text": "Two", "link": "https://two.test"}], "type": "ordered"}),
        ),
        Block::new(
            "data-table",
            json!({"headers": ["A", "B"], "rows": [["1", "2"], ["3", "4"]]}),
        ),
        Block::new(
            "countdown",
            json!({"end_date": "2030-12-31T23:59:59", "label": "Sale ends in"}),
        ),
        Block::new(
            "logo-grid",
            json!({"logos": ["https://l.test/1.png"], "cols": 2}),
        ),
        Block::new("rating", json!({"stars": 4, "author": "Ann"})),
        Block::new(
            "footer",
            json!({"unsubscribe_url": "https://u.test", "copyright": "\u{a9} Acme"}),
        ),
    ]
}

#[test]
fn export_and_plaintext() {
    let editor = MailEditor::new(MailEditorConfig {
        app_url: "https://app.example.com/".into(),
        ..MailEditorConfig::default()
    });
    let blocks = sample_blocks();
    let Value::Object(settings) = json!({"bg_color": "#f0f0f0", "font_family": "Georgia, serif", "dark_bg_color": "@bg_color"})
    else {
        unreachable!()
    };
    let html = editor.export(&blocks, &settings).unwrap();
    contains(
        &html,
        &[
            "<!DOCTYPE",
            r#"xmlns:v="urn:schemas-microsoft-com:vml""#,
            "prefers-color-scheme: dark",
            "#f0f0f0",
            "Georgia, serif",
            "background-color: #f0f0f0 !important",
            "Hidden &lt;preview&gt;",
            "<h3 ",
            "First &amp; &lt;Heading&gt;",
            "font-size:20px",
            "<b>Bold</b> text",
            "<!--[if mso]>",
            "v:roundrect",
            r#"arcsize="9%""#,
            "display:block",
            r#"width="70%""#,
            r#"href="https://two.test""#,
            "2.</span>",
            "background-color:#f8f9fa;padding:8px 12px",
            "https://app.example.com/mail-editor/countdown?end=2030-12-31T23%3A59%3A59&amp;tz=America%2FSao_Paulo",
            r#"alt="Sale ends in""#,
            r#"width="50%""#,
            r#"width="244""#,
            "\u{2605}\u{2605}\u{2605}\u{2605}\u{2606}",
            "&mdash; Ann",
        ],
    );
    assert!(!html.contains("Should be ignored"));
    assert_eq!(html.matches(".two-col-td {").count(), 1);
    assert!(html.find("First &amp;") < html.find("Click Me"));

    for kind in editor.catalog() {
        let out = editor
            .render_block(&Block::new(kind.kind.clone(), Value::Null))
            .unwrap();
        assert!(
            !out.is_empty() || kind.kind == "image",
            "{} renders nothing",
            kind.kind
        );
        assert!(
            !out.contains("undefined") && !out.contains("None"),
            "{}: {out}",
            kind.kind
        );
    }

    let text = plaintext(&blocks);
    contains(
        &text,
        &[
            "FIRST & <HEADING>\n========",
            "Bold text\nnext",
            "Click Me: https://example.com",
            "  1. One\n  2. Two",
            "A | B\n-----\n1 | 2",
            "****/5\n\u{2014} Ann",
            "Unsubscribe: https://u.test\n\u{a9} Acme",
        ],
    );
    assert_eq!(validate(&blocks[1..3]).len(), 2);

    let Value::Object(theme) =
        json!({"text_color": "#111111", "button_bg": "#222222", "font_family": "Inter"})
    else {
        unreachable!()
    };
    let themed = apply_theme(&blocks[1..4], &theme);
    assert_eq!(themed[0].props["color"], "#111111");
    assert_eq!(themed[2].props["bg_color"], "#222222");
    assert_eq!(themed[1].props["font_family"], "Inter");
}

#[test]
fn checks() {
    let blocks = vec![
        Block::new("image", json!({"src": "http://localhost/x.png"})),
        Block::new(
            "button",
            json!({"text": "click here", "url": "#", "bg_color": "#ffffff", "text_color": "#eeeeee"}),
        ),
        Block::new(
            "heading",
            json!({"text": "FREE CASH WINNER URGENT", "level": "h1"}),
        ),
        Block::new("heading", json!({"text": "x", "level": "h3"})),
        Block::new(
            "paragraph",
            json!({"html": "Go to https://bit.ly/x", "font_size": 11}),
        ),
    ];
    let quality = statuses(&quality_check("Hi", &blocks));
    for (label, want) in [
        ("Preheader", "warning"),
        ("Unsubscribe", "error"),
        ("Image Alt Text", "warning"),
        ("Subject Line", "warning"),
        ("Button URLs", "error"),
        ("Images Hosted", "error"),
        ("Font Size", "warning"),
        ("Spam Score", "warning"),
    ] {
        assert_eq!(quality[label], want, "quality {label}");
    }
    let (score, checks) = spam_score("", &blocks);
    let spam = statuses(&checks);
    assert!(score < 50, "score {score}");
    assert_eq!(spam["Subject Line"], "error");
    assert_eq!(spam["Unsubscribe"], "error");
    assert_eq!(spam["Spam Words"], "warning");
    assert_eq!(spam["ALL CAPS"], "warning");

    let a11y = statuses(&accessibility_check(&blocks));
    assert_eq!(a11y["Image Alt Text"], "error");
    assert_eq!(a11y["Color Contrast"], "warning");
    assert_eq!(a11y["Link Text"], "warning");
    assert_eq!(a11y["Heading Hierarchy"], "warning");
    assert_eq!(a11y["Button Labels"], "ok");
    assert!((contrast_ratio("#000", "#ffffff") - 21.0).abs() < f64::EPSILON);
}

#[tokio::test]
async fn check_links_requests_each_url() {
    app("links")
        .scope(async || {
            let http = client::fake()
                .with("links.test/get-only", |request: &Request| {
                    if request.method() == "HEAD" { 405 } else { 200 }
                })
                .with("links.test/gone", 404);
            let base = "https://links.test";
            let blocks = vec![
                Block::new("button", json!({"url": format!("{base}/get-only")})),
                Block::new(
                    "paragraph",
                    json!({"html": format!(r#"<a href="{base}/gone">x</a> <a href="https://x.test/{{{{token}}}}">y</a>"#)}),
                ),
                Block::new(
                    "footer",
                    json!({"unsubscribe_url": format!("{base}/get-only"), "social_links": [{"url": "http://localhost/fb"}]}),
                ),
            ];
            let links = extract_links(&blocks);
            assert_eq!(links.len(), 4);
            assert_eq!(links[3].block_type, "footer (social)");
            let results: Vec<String> = check_links(&blocks).await.into_iter().map(|r| r.status).collect();
            assert_eq!(results, ["ok", "error", "skipped", "warning"]);
            http.assert_sent_count(3);
            Ok::<(), laravel::Error>(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn templates_workflow_and_mail() {
    let app = app("workflow");
    app.command("mail-editor:make-template --category=marketing Black Friday")
        .await
        .assert_successful()
        .assert_output_contains("Template 'Black Friday' created successfully");
    app.command("mail-editor:make-template Black-Friday")
        .await
        .assert_failed();
    app.scope(async || {
        let events = laravel::event::fake();
        let mut tpl = EmailTemplate::find_by_slug("black-friday").await?.unwrap();
        assert!(tpl.is_active);
        assert_eq!(tpl.current_status(), TemplateStatus::Draft);
        assert_eq!(tpl.blocks.0.len(), 5);
        assert_eq!(tpl.blocks.0[2].props["cta_text"], "Learn More");
        update!(tpl {
            subject: "Hi {{name}}".to_owned(),
            blocks: Json(vec![
                Block {
                    id: "b_1".into(),
                    ..Block::new(
                        "heading",
                        json!({"text": "Welcome, {{name}}! Code {{code}}"})
                    )
                },
                Block {
                    id: "b_2".into(),
                    ..Block::new("paragraph", json!({"html": "Company: {{company|Acme}}"}))
                },
            ]),
        })
        .await?;

        let emails = mail::fake();
        let message =
            laravel_rust_mail_editor::mail("black-friday", &json!({"name": "Jefferson"})).await?;
        mail::to("j@example.com").send(message).await?;
        emails.assert_sent_where::<Message>(|sent| {
            sent.subject() == "Hi Jefferson"
                && sent
                    .html()
                    .is_some_and(|h| h.contains("Welcome, Jefferson! Code {{code}}"))
                && sent.text().is_some_and(|t| t.contains("Company: Acme"))
        });
        assert!(
            laravel_rust_mail_editor::mail("nope", &Value::Null)
                .await
                .is_err()
        );

        // Workflow
        assert!(tpl.approve("ann").await.is_err(), "draft -> approved");
        tpl.submit_for_review("bob").await?;
        tpl.approve("ann").await?;
        assert_eq!(tpl.current_status(), TemplateStatus::Approved);
        assert_eq!(tpl.approved_by.as_deref(), Some("ann"));
        assert!(!tpl.is_editable("ann").await?);
        tpl.reject_to_draft("ann").await?;
        let activity = tpl.activities().await?;
        assert_eq!(activity.len(), 3);
        assert_eq!(activity[2].action, ActivityAction::Rejected.as_str());
        assert!(tpl.approved_by.is_none());
        events.assert_dispatched_times::<TemplateStatusChanged>(3);

        // Locks
        tpl.lock("ann").await?;
        assert!(tpl.is_locked_by_other("bob").await?);
        assert!(tpl.is_editable("ann").await?);
        update!(tpl {
            lock_expires_at: Some(Timestamp::now() - std::time::Duration::from_secs(60))
        })
        .await?;
        Ok::<(), laravel::Error>(())
    })
    .await
    .unwrap();
    app.command("mail-editor:release-locks")
        .await
        .assert_successful()
        .assert_output_contains("Released 1 expired lock(s).");

    app.scope(async || {
        let mut tpl = EmailTemplate::find_by_slug("black-friday").await?.unwrap();
        assert!(tpl.locked_by.is_none());

        // Versions
        let v1 = tpl.create_version("first", "ann").await?;
        update!(tpl {
            subject: "Changed".to_owned()
        })
        .await?;
        let v2 = tpl.create_version("", "").await?;
        assert_eq!((v1.version_number, v2.version_number), (1, 2));
        tpl.restore_version(v1.id).await?;
        assert_eq!(tpl.subject, "Hi {{name}}");
        assert!(tpl.restore_version(999).await.is_err());

        // Import / export
        let data = tpl.export_json();
        contains(
            &data,
            &[r#""format": "mail-editor""#, r#""name": "Black Friday""#],
        );
        let imported =
            import_json(&data.replacen(r#""type": "paragraph""#, r#""type": "bogus""#, 1)).await?;
        assert_eq!(imported.name, "Black Friday (import 1)");
        assert!(!imported.is_active);
        assert_eq!(imported.blocks.0.len(), 1);
        assert_ne!(imported.blocks.0[0].id, "b_1");
        assert!(
            import_json(r#"{"format":"other","template":{"blocks":[]}}"#)
                .await
                .is_err()
        );
        assert!(import_json("not json").await.is_err());

        // A/B variants
        create!(EmailTemplateVariant {
            template_id: tpl.id,
            name: "B".to_owned(),
            send_percentage: 100,
            blocks: Json(vec![Block::new("heading", json!({"text": "Version B"}))]),
            settings: None,
        })
        .await?;
        let (_, variant) = select_variant("black-friday", "user-1").await?;
        let variant = variant.expect("variant B");
        assert_eq!(variant.name, "B");
        assert!(variant.render(&Value::Null)?.contains("Version B"));
        assert!(valid_percentages(&tpl).await?);
        Ok::<(), laravel::Error>(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn routes() {
    let app = app("routes");
    let blocks: String = url::form_urlencoded::byte_serialize(
        br#"[{"type":"two-columns","props":{"left_content":"Left side"}}]"#,
    )
    .collect();
    app.get(format!(
        "/mail-editor/preview?client=mobile&blocks={blocks}"
    ))
    .await
    .assert_ok()
    .assert_see("Left side")
    .assert_see("max-width: 375px")
    .assert_see(".two-col-td {");
    app.get("/mail-editor/preview?blocks=not-json")
        .await
        .assert_ok()
        .assert_see("Email Preview");
    app.get("/mail-editor/countdown?end=2999-01-01&w=2000&h=50&style=dark")
        .await
        .assert_ok()
        .assert_header("content-type", "image/png")
        .assert_header("cache-control", "no-cache, no-store, must-revalidate");
    app.get("/mail-editor/countdown?end=2000-01-01")
        .await
        .assert_ok()
        .assert_header("content-type", "image/png");

    let png = countdown_image("1d 02h 03m 04s", 800, 50, "dark", false).unwrap();
    let decoder = png::Decoder::new(std::io::Cursor::new(png));
    let reader = decoder.read_info().unwrap();
    assert_eq!((reader.info().width, reader.info().height), (800, 50));
}
