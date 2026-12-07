use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("email_template_categories", |table| {
            table.id();
            table.string("name");
            table.string("slug").unique();
            table.string("color").nullable();
            table.string("icon").nullable();
            table.text("description").nullable();
            table
                .foreign_id("parent_id")
                .nullable()
                .references("email_template_categories")
                .null_on_delete();
            table.integer("sort_order").default(0).index();
            table.timestamp("created_at");
            table.timestamp("updated_at");
            table.timestamp("deleted_at").nullable();
        })
        .await?;
    tx.schema()
        .create("email_templates", |table| {
            table.id();
            table.string("name");
            table.string("slug").unique();
            table.string("subject");
            table.text("preheader").nullable();
            table.json("blocks");
            table.json("settings").nullable();
            table.string("category").length(20).nullable().index();
            table
                .foreign_id("category_id")
                .nullable()
                .references("email_template_categories")
                .null_on_delete();
            table.boolean("is_active").default(true).index();
            table.string("status").length(20).default("draft").index();
            table.string("locked_by").nullable();
            table.timestamp("locked_at").nullable();
            table.timestamp("lock_expires_at").nullable();
            table.string("approved_by").nullable();
            table.timestamp("approved_at").nullable();
            table.timestamp("created_at");
            table.timestamp("updated_at");
            table.timestamp("deleted_at").nullable();
        })
        .await?;
    tx.schema()
        .create("saved_email_blocks", |table| {
            table.id();
            table.string("name");
            table.text("description").nullable();
            table.string("thumbnail").nullable();
            table.string("type").length(30).index();
            table.json("props");
            table.big_integer("user_id").nullable();
            table.boolean("is_global").default(false);
            table.string("category").nullable().index();
            table.timestamp("created_at");
            table.timestamp("updated_at");
            table.timestamp("deleted_at").nullable();
            table.index(["user_id", "is_global"]);
        })
        .await?;
    tx.schema()
        .create("email_template_variants", |table| {
            table.id();
            table
                .foreign_id("template_id")
                .references("email_templates")
                .cascade_on_delete();
            table.string("name");
            table.json("blocks");
            table.json("settings").nullable();
            table.integer("send_percentage").default(50);
            table.boolean("is_winner").default(false);
            table.big_integer("sends_count").default(0);
            table.big_integer("opens_count").default(0);
            table.big_integer("clicks_count").default(0);
            table.timestamp("created_at");
            table.timestamp("updated_at");
            table.index(["template_id"]);
        })
        .await?;
    tx.schema()
        .create("email_template_versions", |table| {
            table.id();
            table
                .foreign_id("template_id")
                .references("email_templates")
                .cascade_on_delete();
            table.integer("version_number");
            table.json("blocks");
            table.json("settings").nullable();
            table.string("subject");
            table.text("preheader").nullable();
            table.string("reason").nullable();
            table.string("created_by").nullable();
            table.timestamp("created_at");
            table.index(["template_id", "version_number"]);
        })
        .await?;
    tx.schema()
        .create("email_brand_kits", |table| {
            table.id();
            table.string("name");
            table.string("slug").unique();
            table.boolean("is_default").default(false);
            table.string("logo_url").nullable();
            table.string("logo_alt").nullable();
            table.json("colors");
            table.json("typography");
            table.json("social_links").nullable();
            table.text("footer_address").nullable();
            table.string("unsubscribe_url").nullable();
            table.timestamp("created_at");
            table.timestamp("updated_at");
            table.timestamp("deleted_at").nullable();
        })
        .await?;
    tx.schema()
        .create("email_template_activities", |table| {
            table.id();
            table
                .foreign_id("template_id")
                .references("email_templates")
                .cascade_on_delete();
            table.string("action").length(30).index();
            table.string("performed_by").nullable();
            table.json("metadata").nullable();
            table.timestamp("created_at");
            table.index(["template_id", "action"]);
            table.index(["template_id", "created_at"]);
        })
        .await?;
    tx.schema()
        .create("email_template_notifications", |table| {
            table.id();
            table
                .foreign_id("template_id")
                .references("email_templates")
                .cascade_on_delete();
            table.string("type").length(30).index();
            table.string("notifiable_type");
            table.big_integer("notifiable_id");
            table.text("message").nullable();
            table.timestamp("read_at").nullable();
            table.timestamp("created_at");
            table.timestamp("updated_at");
            table.index(["notifiable_type", "notifiable_id"]);
            table.index(["template_id", "type"]);
        })
        .await?;
    tx.schema()
        .create("email_template_schedules", |table| {
            table.id();
            table
                .foreign_id("template_id")
                .references("email_templates")
                .cascade_on_delete();
            table.string("status").length(20).default("pending").index();
            table.timestamp("scheduled_at");
            table.timestamp("sent_at").nullable();
            table.string("recipients_type").length(30);
            table.json("recipients");
            table.json("variables").nullable();
            table
                .foreign_id("variant_id")
                .nullable()
                .references("email_template_variants")
                .null_on_delete();
            table.string("scheduled_by").nullable();
            table.string("cancelled_by").nullable();
            table.timestamp("cancelled_at").nullable();
            table.text("cancel_reason").nullable();
            table.timestamp("created_at");
            table.timestamp("updated_at");
            table.timestamp("deleted_at").nullable();
            table.index(["status", "scheduled_at"]);
            table.index(["template_id"]);
        })
        .await?;
    tx.schema()
        .create("email_themes", |table| {
            table.id();
            table.string("name");
            table.string("slug").unique();
            table.boolean("is_default").default(false).index();
            table.boolean("is_system").default(false).index();
            table.json("colors");
            table.json("typography");
            table.timestamp("created_at");
            table.timestamp("updated_at");
            table.timestamp("deleted_at").nullable();
        })
        .await
}
