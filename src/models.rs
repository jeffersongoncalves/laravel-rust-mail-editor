//! The ten tables.

use laravel::db::Json;
use laravel::model::{model, update};
use laravel::time::Timestamp;
use serde_json::Value;

use crate::render::{Block, Props};

/// An email template (`email_templates`).
#[model(table = "email_templates")]
pub struct EmailTemplate {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub subject: String,
    pub preheader: Option<String>,
    pub blocks: Json<Vec<Block>>,
    pub settings: Option<Json<Props>>,
    /// A [`TemplateCategory`](crate::TemplateCategory) value.
    pub category: Option<String>,
    pub category_id: Option<i64>,
    #[default]
    pub is_active: bool,
    /// A [`TemplateStatus`](crate::TemplateStatus) value; read it with `current_status()`.
    #[default]
    pub status: String,
    pub locked_by: Option<String>,
    pub locked_at: Option<Timestamp>,
    pub lock_expires_at: Option<Timestamp>,
    pub approved_by: Option<String>,
    pub approved_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub deleted_at: Option<Timestamp>,
}

/// An A/B variant of a template (`email_template_variants`).
#[model(table = "email_template_variants")]
pub struct EmailTemplateVariant {
    pub id: i64,
    pub template_id: i64,
    pub name: String,
    pub blocks: Json<Vec<Block>>,
    pub settings: Option<Json<Props>>,
    #[default]
    pub send_percentage: i32,
    #[default]
    pub is_winner: bool,
    #[default]
    pub sends_count: i64,
    #[default]
    pub opens_count: i64,
    #[default]
    pub clicks_count: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A snapshot of a template (`email_template_versions`).
#[model(table = "email_template_versions")]
pub struct EmailTemplateVersion {
    pub id: i64,
    pub template_id: i64,
    pub version_number: i32,
    pub blocks: Json<Vec<Block>>,
    pub settings: Option<Json<Props>>,
    pub subject: String,
    pub preheader: Option<String>,
    pub reason: Option<String>,
    pub created_by: Option<String>,
    pub created_at: Timestamp,
}

/// A template's audit entry (`email_template_activities`).
#[model(table = "email_template_activities")]
pub struct EmailTemplateActivity {
    pub id: i64,
    pub template_id: i64,
    /// An [`ActivityAction`](crate::ActivityAction) value.
    pub action: String,
    pub performed_by: Option<String>,
    pub metadata: Option<Json<Value>>,
    pub created_at: Timestamp,
}

/// A template folder (`email_template_categories`), nested through `parent_id`.
#[model(table = "email_template_categories")]
pub struct EmailTemplateCategory {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub color: Option<String>,
    pub icon: Option<String>,
    pub description: Option<String>,
    pub parent_id: Option<i64>,
    #[default]
    pub sort_order: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub deleted_at: Option<Timestamp>,
}

impl EmailTemplateCategory {
    /// `"Root > Child > This"`.
    ///
    /// # Errors
    ///
    /// When a query fails.
    pub async fn full_path(&self) -> laravel::Result<String> {
        let mut parts = vec![self.name.clone()];
        let mut parent = self.parent_id;
        while let Some(id) = parent {
            let Some(category) = Self::find(id).await? else {
                break;
            };
            parts.insert(0, category.name);
            parent = category.parent_id;
        }
        Ok(parts.join(" > "))
    }
}

/// A reusable block (`saved_email_blocks`), per user or global.
#[model(table = "saved_email_blocks")]
pub struct SavedEmailBlock {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub thumbnail: Option<String>,
    #[column("type")]
    pub kind: String,
    pub props: Json<Props>,
    pub user_id: Option<i64>,
    #[default]
    pub is_global: bool,
    pub category: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub deleted_at: Option<Timestamp>,
}

impl SavedEmailBlock {
    /// The global saved blocks plus the user's own.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn for_user(user_id: i64) -> laravel::Result<Vec<Self>> {
        Self::query()
            .filter(
                Self::deleted_at.is_null()
                    & laravel::db::any([Self::user_id.eq(user_id), Self::is_global.eq(true)]),
            )
            .get()
            .await
    }
}

/// A color/typography preset (`email_themes`).
#[model(table = "email_themes")]
pub struct EmailTheme {
    pub id: i64,
    pub name: String,
    pub slug: String,
    #[default]
    pub is_default: bool,
    #[default]
    pub is_system: bool,
    pub colors: Json<Props>,
    pub typography: Json<Props>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub deleted_at: Option<Timestamp>,
}

/// A brand's logo, colors, typography and footer data (`email_brand_kits`).
#[model(table = "email_brand_kits")]
pub struct EmailBrandKit {
    pub id: i64,
    pub name: String,
    pub slug: String,
    #[default]
    pub is_default: bool,
    pub logo_url: Option<String>,
    pub logo_alt: Option<String>,
    pub colors: Json<Props>,
    pub typography: Json<Props>,
    pub social_links: Option<Json<Value>>,
    pub footer_address: Option<String>,
    pub unsubscribe_url: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub deleted_at: Option<Timestamp>,
}

fn merge(a: &Props, b: &Props) -> Props {
    a.iter()
        .chain(b)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

macro_rules! preset {
    ($model:ident) => {
        impl $model {
            /// Colors and typography merged, ready for [`apply_theme`](crate::apply_theme).
            #[must_use]
            pub fn theme_props(&self) -> Props {
                merge(&self.colors.0, &self.typography.0)
            }

            /// The one marked default.
            ///
            /// # Errors
            ///
            /// When the query fails.
            pub async fn find_default() -> laravel::Result<Option<Self>> {
                Self::query()
                    .filter(Self::deleted_at.is_null() & Self::is_default.eq(true))
                    .first()
                    .await
            }

            /// Make this the only default one.
            ///
            /// # Errors
            ///
            /// When a write fails.
            pub async fn make_default(&mut self) -> laravel::Result<()> {
                Self::query()
                    .filter(Self::is_default.eq(true))
                    .update()
                    .is_default(false)
                    .await?;
                update!(self { is_default: true }).await?;
                Ok(())
            }
        }
    };
}

preset!(EmailTheme);
preset!(EmailBrandKit);

/// A review notification about a template (`email_template_notifications`).
#[model(table = "email_template_notifications")]
pub struct EmailTemplateNotification {
    pub id: i64,
    pub template_id: i64,
    /// `submitted_for_review`, `approved` or `rejected`.
    #[column("type")]
    pub kind: String,
    pub notifiable_type: String,
    pub notifiable_id: i64,
    pub message: Option<String>,
    pub read_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl EmailTemplateNotification {
    /// # Errors
    ///
    /// When the write fails.
    pub async fn mark_as_read(&mut self) -> laravel::Result<()> {
        update!(self {
            read_at: Some(Timestamp::now())
        })
        .await?;
        Ok(())
    }

    #[must_use]
    pub const fn is_read(&self) -> bool {
        self.read_at.is_some()
    }
}

/// A planned send of a template (`email_template_schedules`).
#[model(table = "email_template_schedules")]
pub struct EmailTemplateSchedule {
    pub id: i64,
    pub template_id: i64,
    /// A [`ScheduleStatus`](crate::ScheduleStatus) value.
    #[default]
    pub status: String,
    pub scheduled_at: Timestamp,
    pub sent_at: Option<Timestamp>,
    pub recipients_type: String,
    pub recipients: Json<Value>,
    pub variables: Option<Json<Value>>,
    pub variant_id: Option<i64>,
    pub scheduled_by: Option<String>,
    pub cancelled_by: Option<String>,
    pub cancelled_at: Option<Timestamp>,
    pub cancel_reason: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub deleted_at: Option<Timestamp>,
}

impl EmailTemplateSchedule {
    /// Pending schedules whose time has come.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn due() -> laravel::Result<Vec<Self>> {
        Self::query()
            .filter(
                Self::deleted_at.is_null()
                    & Self::status.eq("pending")
                    & Self::scheduled_at.le(Timestamp::now()),
            )
            .get()
            .await
    }

    /// # Errors
    ///
    /// When the write fails.
    pub async fn cancel(&mut self, by: Option<&str>, reason: Option<&str>) -> laravel::Result<()> {
        update!(self {
            status: "cancelled".to_owned(),
            cancelled_by: by.map(str::to_owned),
            cancelled_at: Some(Timestamp::now()),
            cancel_reason: reason.map(str::to_owned),
        })
        .await?;
        Ok(())
    }

    /// # Errors
    ///
    /// When the write fails.
    pub async fn mark_as_sent(&mut self) -> laravel::Result<()> {
        update!(self {
            status: "sent".to_owned(),
            sent_at: Some(Timestamp::now()),
        })
        .await?;
        Ok(())
    }

    /// # Errors
    ///
    /// When the write fails.
    pub async fn mark_as_failed(&mut self) -> laravel::Result<()> {
        update!(self {
            status: "failed".to_owned()
        })
        .await?;
        Ok(())
    }

    /// # Errors
    ///
    /// When the write fails.
    pub async fn mark_as_processing(&mut self) -> laravel::Result<()> {
        update!(self {
            status: "processing".to_owned()
        })
        .await?;
        Ok(())
    }
}
