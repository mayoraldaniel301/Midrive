//! Utilidades de fecha/hora con la crate `time` (sustituye a chrono,
//! sin mantener). El formato generado es siempre
//! `AAAA-MM-DDTHH:MM:SS.microsegundos+00:00`, compatible con las cadenas
//! que ya había en la BD (comparables lexicográficamente).

use time::{format_description::BorrowedFormatItem, OffsetDateTime};

static FMT: &[BorrowedFormatItem<'_>] = time::macros::format_description!(
    version = 2,
    "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:6]+00:00"
);

pub fn now_rfc3339() -> String {
    fmt(&OffsetDateTime::now_utc())
}

pub fn fmt(t: &OffsetDateTime) -> String {
    t.format(FMT).unwrap_or_else(|_| t.to_string())
}

pub fn now_unix() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

pub fn parse(s: &str) -> Option<OffsetDateTime> {
    // Acepta nuestro formato y el RFC3339 estándar (con Z o desplazamiento).
    if let Ok(t) = OffsetDateTime::parse(s, FMT) {
        return Some(t);
    }
    OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).ok()
}
