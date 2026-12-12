use app::actions::{chamber_control as control, production, production_commands as commands};
use laravel::{db, str, time::civil::Date};
use serde_json::{Value, json};

pub async fn place(
    actor: i64,
    chamber: i64,
    code: &str,
    quantity: &str,
    origin: Date,
    on: Date,
) -> laravel::Result<Value> {
    control::lock(chamber).await?;
    control::sync(chamber, on, actor, "synchronized", None).await?;
    let command = commands::begin(str::uuid(), actor, "receive", on, "Test stock", &json!({})).await?;
    let lot=db::query!("INSERT INTO lots(code,created_on,unit,initial_quantity,command_id) VALUES ({code},{origin},'pieces',{quantity}::numeric,{command}) RETURNING id").insert_returning_id().await?.unwrap();
    let portion=db::query!("INSERT INTO lot_portions(lot_id,chamber_id,quantity,command_id) VALUES ({lot},{chamber},{quantity}::numeric,{command}) RETURNING id").insert_returning_id().await?.unwrap();
    production::reselect_automatic(chamber, on, actor, command, "reference_replaced").await?;
    db::query!("UPDATE chamber_controls SET last_operation_on={on} WHERE chamber_id={chamber}")
        .update()
        .await?;
    let state = control::sync(chamber, on, actor, "lot_received", Some(command)).await?;
    commands::seal(
        command,
        json!({"operation_id":command,"lot_id":lot,"portion_id":portion,"setpoint":state}),
    )
    .await
}
