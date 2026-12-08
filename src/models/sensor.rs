use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct Sensor {
    pub id: i64,
    pub source_id: i64,
    pub entity_key: String,
    pub metric: String,
    pub name: String,
    #[default]
    pub created_at: Timestamp,
    pub archived_at: Option<Timestamp>,
    #[default]
    pub catalogue_revision: i32,
}
