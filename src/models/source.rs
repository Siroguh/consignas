use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

#[model]
pub struct Source {
    pub id: i64,
    pub installation_key: Uuid,
    pub name: String,
    #[default]
    pub created_at: Timestamp,
    pub archived_at: Option<Timestamp>,
}
