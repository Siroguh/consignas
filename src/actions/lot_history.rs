use super::{lot_registrations::Gap, production_commands as commands};
use laravel::{db, prelude::*, str::Uuid, validation::invalid};
use serde_json::{Value, json};

pub async fn record(
    lot: i64,
    actor: i64,
    key: Uuid,
    expected: i32,
    gaps: &[Gap],
    reason: &str,
) -> laravel::Result<Value> {
    let payload = json!({"lot_id":lot,"actor_id":actor,"expected_revision":expected,"gaps":gaps,"reason":reason});
    db::transaction(async |_| {
        if let Some(receipt)=commands::replay(key,&payload).await? {return Ok(receipt);}
        db::query!("SELECT id FROM lots WHERE id={lot} FOR NO KEY UPDATE").scalar::<i64>().await?.or_abort(404)?;
        let current=db::query!("SELECT COALESCE(max(revision),0) FROM lot_history_revisions WHERE lot_id={lot}").scalar::<i32>().await?.unwrap_or(0);
        if current!=expected || current==i32::MAX {return Err(laravel::abort(409));}
        let earliest=db::query!("SELECT due_on FROM effective_lot_intakes WHERE lot_id={lot}").scalar::<laravel::time::civil::Date>().await?.or_abort(422)?;
        if gaps.len()>1000 {return Err(laravel::abort(422));}
        for (index,gap) in gaps.iter().enumerate() {
            if gap.from<earliest || gap.from>=gap.to || gap.to>commands::today()?
                || gaps[..index].iter().any(|other|gap.from<other.to&&other.from<gap.to) {
                invalid!(gaps => "History gaps must be non-overlapping, after the initial stay and end no later than today.");
            }
        }
        let today=commands::today()?;
        let command=commands::begin(key,actor,"history_knowledge",today,reason,&payload).await?;
        let revision=current+1;
        let gaps=json!(gaps);
        db::query!("INSERT INTO lot_history_revisions(lot_id,revision,gaps,command_id) VALUES({lot},{revision},{gaps},{command})").insert().await?;
        // A knowledge correction invalidates every chamber in the declared route, including empty ones...
        db::query!("UPDATE deviation_generation SET generation=generation+1 WHERE id=1").update().await?;
        commands::seal(command,json!({"operation_id":command,"lot_id":lot,"revision":revision,"gaps":gaps})).await
    }).await
}

pub async fn show(lot: i64) -> laravel::Result<Value> {
    db::query!("SELECT id FROM lots WHERE id={lot}")
        .scalar::<i64>()
        .await?
        .or_abort(404)?;
    let data=db::query!("SELECT to_jsonb(h) || jsonb_build_object('actor_id',c.actor_id,'recorded_at',c.recorded_at,'reason',c.reason)
        FROM lot_history_revisions h JOIN production_commands c ON c.id=h.command_id WHERE h.lot_id={lot} ORDER BY h.revision DESC")
        .select_as::<Value>().await?;
    Ok(
        json!({"revision":data.first().map_or(json!(0),|row|row["revision"].clone()),
        "gaps":data.first().map_or(json!([]),|row|row["gaps"].clone()),"revisions":data}),
    )
}
