use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct Chamber {
    pub id: i64,
    pub code: String,
    pub name: String,
    #[default]
    pub kind: String,
    #[default]
    pub catalogue_revision: i32,
    #[default]
    pub created_at: Timestamp,
    pub archived_at: Option<Timestamp>,
}
