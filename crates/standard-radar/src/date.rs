//! Civil-date helpers (no external crates) + local "today" / timestamp.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

pub fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

impl Date {
    pub fn new(y: i32, m: u32, d: u32) -> Option<Date> {
        if !(1..=9999).contains(&y) || !(1..=12).contains(&m) {
            return None;
        }
        if d < 1 || d > days_in_month(y, m) {
            return None;
        }
        Some(Date { y, m, d })
    }

    /// Days since 1970-01-01 (proleptic Gregorian, Hinnant's algorithm).
    pub fn days(self) -> i64 {
        let y = self.y as i64;
        let m = self.m as i64;
        let d = self.d as i64;
        let y = if m <= 2 { y - 1 } else { y };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = if m > 2 { m - 3 } else { m + 9 };
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146097 + doe - 719468
    }

    pub fn from_days(z: i64) -> Date {
        let z = z + 719468;
        let era = if z >= 0 { z } else { z - 146096 } / 146097;
        let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = if m <= 2 { y + 1 } else { y };
        Date {
            y: y as i32,
            m: m as u32,
            d: d as u32,
        }
    }

    pub fn isoformat(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.y, self.m, self.d)
    }
}

#[cfg(windows)]
mod win_time {
    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    pub struct SystemTime {
        pub year: u16,
        pub month: u16,
        pub day_of_week: u16,
        pub day: u16,
        pub hour: u16,
        pub minute: u16,
        pub second: u16,
        pub milliseconds: u16,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct TimeZoneInformation {
        pub bias: i32,
        pub standard_name: [u16; 32],
        pub standard_date: SystemTime,
        pub standard_bias: i32,
        pub daylight_name: [u16; 32],
        pub daylight_date: SystemTime,
        pub daylight_bias: i32,
    }

    extern "system" {
        pub fn GetLocalTime(lp_system_time: *mut SystemTime);
        pub fn GetTimeZoneInformation(lp_time_zone_information: *mut TimeZoneInformation) -> u32;
    }
}

/// Local wall clock: (year, month, day, hour, minute, second, utc_offset_minutes).
pub fn local_now_parts() -> (i32, u32, u32, u32, u32, u32, i32) {
    #[cfg(windows)]
    {
        unsafe {
            let mut st = win_time::SystemTime::default();
            win_time::GetLocalTime(&mut st);
            let mut tzi: win_time::TimeZoneInformation = std::mem::zeroed();
            let id = win_time::GetTimeZoneInformation(&mut tzi);
            let bias = if id == 2 {
                tzi.bias + tzi.daylight_bias
            } else {
                tzi.bias
            };
            let offset = -bias;
            (
                st.year as i32,
                st.month as u32,
                st.day as u32,
                st.hour as u32,
                st.minute as u32,
                st.second as u32,
                offset,
            )
        }
    }
    #[cfg(not(windows))]
    {
        let out = std::process::Command::new("date")
            .arg("+%Y %m %d %H %M %S %z")
            .output();
        if let Ok(o) = out {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            let p: Vec<&str> = s.split_whitespace().collect();
            if p.len() >= 7 {
                let y = p[0].parse::<i32>().unwrap_or(1970);
                let mo = p[1].parse::<u32>().unwrap_or(1);
                let d = p[2].parse::<u32>().unwrap_or(1);
                let h = p[3].parse::<u32>().unwrap_or(0);
                let mi = p[4].parse::<u32>().unwrap_or(0);
                let se = p[5].parse::<u32>().unwrap_or(0);
                let z = p[6];
                let sign = if z.starts_with('-') { -1 } else { 1 };
                let hh = z.get(1..3).and_then(|x| x.parse::<i32>().ok()).unwrap_or(0);
                let mm = z.get(3..5).and_then(|x| x.parse::<i32>().ok()).unwrap_or(0);
                return (y, mo, d, h, mi, se, sign * (hh * 60 + mm));
            }
        }
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let days = secs.div_euclid(86400);
        let rem = secs.rem_euclid(86400);
        let dt = Date::from_days(days);
        (
            dt.y,
            dt.m,
            dt.d,
            (rem / 3600) as u32,
            ((rem % 3600) / 60) as u32,
            (rem % 60) as u32,
            0,
        )
    }
}

pub fn today_local() -> Date {
    let (y, m, d, ..) = local_now_parts();
    Date::new(y, m, d).unwrap_or(Date {
        y: 1970,
        m: 1,
        d: 1,
    })
}

/// Python `time.strftime("%Y-%m-%dT%H:%M:%S%z")`.
pub fn local_timestamp() -> String {
    let (y, mo, d, h, mi, s, off) = local_now_parts();
    let sign = if off < 0 { '-' } else { '+' };
    let a = off.abs();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}{:02}{:02}",
        y,
        mo,
        d,
        h,
        mi,
        s,
        sign,
        a / 60,
        a % 60
    )
}
