use std::sync::OnceLock;
use std::time::Instant as StdInstant;

use chrono::{LocalResult, Offset as _, TimeZone};
use chrono_tz::Tz;
use vn_core::StdErrorClass;
use vn_macros::natives;
use vn_types::NativeError;

vn_macros::vn_record! {
    contract: "src/modules/runtime/time/time_runtime.vn",
    class: "WallResolution",
    pub struct WallResolutionRec;
}

static MONO_ORIGIN: OnceLock<StdInstant> = OnceLock::new();

fn unknown_zone(zone: &str) -> NativeError {
    NativeError::range_error(format!("unknown time zone '{zone}'"))
}

fn zone_of(zone: &str) -> Result<Tz, NativeError> {
    zone.parse::<Tz>().map_err(|_| unknown_zone(zone))
}

fn wall_status(
    zone: &str,
    days: i64,
    secs: i64,
    nanos: i64,
) -> Result<WallResolutionRec, NativeError> {
    let tz = zone_of(zone)?;
    let ce_days = days
        .checked_add(719_163)
        .and_then(|d| i32::try_from(d).ok())
        .ok_or_else(|| NativeError::range_error("the date is out of range".to_string()))?;
    let date = chrono::NaiveDate::from_num_days_from_ce_opt(ce_days)
    .ok_or_else(|| NativeError::range_error("the date is out of range".to_string()))?;
    let time = chrono::NaiveTime::from_num_seconds_from_midnight_opt(
        secs as u32,
        nanos as u32,
    )
    .ok_or_else(|| NativeError::range_error("the time of day is out of range".to_string()))?;
    let naive = chrono::NaiveDateTime::new(date, time);
    let to_ns = |dt: chrono::DateTime<Tz>| {
        dt.timestamp_nanos_opt().ok_or_else(|| {
            NativeError::range_error("the instant is outside the int64 nanosecond range".to_string())
        })
    };
    match tz.from_local_datetime(&naive) {
        LocalResult::Single(dt) => Ok(WallResolutionRec {
            status: 0,
            first: to_ns(dt)?,
            second: 0,
        }),
        LocalResult::Ambiguous(first, second) => Ok(WallResolutionRec {
            status: 1,
            first: to_ns(first)?,
            second: to_ns(second)?,
        }),
        LocalResult::None => Ok(WallResolutionRec {
            status: 2,
            first: 0,
            second: 0,
        }),
    }
}

natives! {
    class WallResolution {}
    nowNs() => {
        (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as i64)
            .map_err(|e| format!("time.now: the system clock is before the Unix epoch: {e}"))).map_err(|e| NativeError::std(StdErrorClass::Std, e))
    },
    monoNs() => {
        Ok(MONO_ORIGIN.get_or_init(StdInstant::now).elapsed().as_nanos() as i64)
    },
    zoneOffsetAtSeconds(zone, ns) => {
        let tz = zone_of(zone)?;
        let secs = ns.div_euclid(1_000_000_000);
        let sub = ns.rem_euclid(1_000_000_000) as u32;
        let dt = tz
            .timestamp_opt(secs, sub)
            .single()
            .ok_or_else(|| {
                NativeError::range_error("the instant is outside the supported range".to_string())
            })?;
        Ok(dt.offset().fix().local_minus_utc() as i64)
    },
    zoneResolveWall(ctx, zone, days, secs, nanos) => {
        let _ = ctx;
        wall_status(zone, days, secs, nanos)
            .and_then(|rec| rec.alloc(ctx).map_err(NativeError::failure))
    },
}
