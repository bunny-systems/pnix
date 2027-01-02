use std::process::Command;

use crate::program::run;

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub(crate) fn upload_date(url: &str) -> Option<i64> {
    let header = run(Command::new("curl")
        .args(["--silent", "--head", "--fail", "--location"])
        .args(["--globoff", "--max-time", "60", "--output", "/dev/null"])
        .args(["--write-out", "%header{last-modified}", "--url", url]))
    .ok()?;
    seconds(&header)
}

// Servers always write it like `Fri, 01 Jan 2027 16:29:57 GMT`.
fn seconds(header: &str) -> Option<i64> {
    let parts: Vec<&str> = header.split_whitespace().collect();
    let [_, day, month, year, time, "GMT"] = parts[..] else {
        return None;
    };
    let month = MONTHS.iter().position(|name| *name == month)?;
    let days = days_since_1970(year.parse().ok()?, month, day.parse().ok()?);

    let time: Vec<i64> = time
        .split(':')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    let [hours, minutes, seconds] = time[..] else {
        return None;
    };
    Some(((days * 24 + hours) * 60 + minutes) * 60 + seconds)
}

fn days_since_1970(year: i64, month: usize, day: i64) -> i64 {
    const DAYS_BEFORE: [i64; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];

    let is_leap_year = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let leap_day = i64::from(is_leap_year && month > 1);
    let past = year - 1;
    let leap_years = past / 4 - past / 100 + past / 400 - 477;
    (year - 1970) * 365 + leap_years + DAYS_BEFORE[month] + leap_day + day - 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_server::{TestServer, UPLOADED};

    #[test]
    fn the_server_is_asked_where_the_url_leads() {
        let server = TestServer::new(&[("/channel", "/release.tar.xz")]);
        assert_eq!(upload_date(&server.url("/channel")), seconds(UPLOADED));
        assert_eq!(upload_date("http://127.0.0.1:1/foo.tar.gz"), None);
    }

    #[test]
    fn a_header_becomes_seconds() {
        for (header, expected) in [
            ("Thu, 01 Jan 1970 00:00:00 GMT", 0),
            ("Tue, 29 Feb 2000 23:59:59 GMT", 951_868_799),
            ("Wed, 01 Mar 2000 00:00:00 GMT", 951_868_800),
            ("Tue, 31 Dec 2024 12:00:00 GMT", 1_735_646_400),
            ("Fri, 01 Jan 2027 16:29:57 GMT", 1_798_820_997),
        ] {
            assert_eq!(seconds(header), Some(expected), "{header}");
        }
    }

    #[test]
    fn anything_else_is_no_date() {
        for header in [
            "",
            "yesterday",
            "Fri, 01 Foo 2027 16:29:57 GMT",
            "Fri, 01 Jan 2027 16:29 GMT",
        ] {
            assert_eq!(seconds(header), None, "{header}");
        }
    }
}
