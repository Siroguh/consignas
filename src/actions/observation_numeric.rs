use laravel::numeric::Decimal;

pub fn parse(text: &str) -> Result<Decimal, String> {
    let value = text.parse::<Decimal>().map_err(|error| error.to_string())?;
    // PostgreSQL NUMERIC::text expands exponents even when Decimal's Display would not...
    let precision = value.fractional_digit_count().max(0) as usize;
    let plain = format!("{value:.precision$}");
    let restored = plain
        .parse::<Decimal>()
        .map_err(|error| format!("Decimal cannot round-trip through PostgreSQL NUMERIC text: {error}"))?;
    if restored != value {
        return Err("Decimal cannot round-trip through PostgreSQL NUMERIC text without losing precision".into());
    }
    Ok(restored)
}
