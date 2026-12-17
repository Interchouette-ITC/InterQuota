//! Human-readable CLI tables.

use interquota_core::display::{provider_name, status_label};
use interquota_core::query::DetectResult;
use interquota_core::robot::{RobotAccountUsage, RobotProvider};
use interquota_core::{Account, Reading};

/// Prints provider capability rows.
pub fn print_providers(providers: &[RobotProvider]) {
    for provider in providers {
        let local = if provider.can_read_local {
            "local"
        } else {
            "-"
        };
        let connect = if provider.can_connect { "connect" } else { "-" };
        println!(
            "{:<16} {:<18} {local:<6} {connect:<8} {}",
            provider.slug, provider.name, provider.description
        );
    }
}

/// Prints detect results.
pub fn print_detect(results: &[DetectResult]) {
    for result in results {
        let name = provider_name(result.provider);
        match (result.supported, result.sessions, &result.error) {
            (false, _, _) => println!("{:<16} unsupported", result.provider.slug()),
            (true, Some(count), _) => {
                println!(
                    "{:<16} {count} local session(s) · {name}",
                    result.provider.slug()
                );
            }
            (true, None, Some(error)) => {
                println!("{:<16} error · {error}", result.provider.slug());
            }
            (true, None, None) => {
                println!("{:<16} none found · {name}", result.provider.slug());
            }
        }
    }
}

/// Prints saved accounts.
pub fn print_accounts(accounts: &[Account]) {
    if accounts.is_empty() {
        println!("No accounts saved.");
        return;
    }
    for account in accounts {
        let label = interquota_core::display::account_label(account);
        println!(
            "{:<16} {:<24} {:<16} {}",
            account.provider.slug(),
            label,
            status_label(account.status),
            account.id
        );
    }
}

/// Prints usage rows.
pub fn print_usage(rows: &[RobotAccountUsage]) {
    if rows.is_empty() {
        println!("No usage observations yet. Import or connect a provider first.");
        return;
    }
    for row in rows {
        println!(
            "{} · {} · {:?} · health={:?}",
            row.provider, row.account, row.status, row.health
        );
        for window in &row.windows {
            let remaining = window
                .remaining_percent
                .map_or_else(|| "-".to_owned(), |value| format!("{value}% left"));
            println!(
                "  {title:<28} {remaining:<12} {}",
                window.reset_description,
                title = window.title
            );
        }
    }
}

/// Prints history readings.
pub fn print_history(readings: &[Reading]) {
    if readings.is_empty() {
        println!("No history for that account.");
        return;
    }
    for reading in readings {
        println!(
            "observed_at={} windows={}",
            reading.observed_at,
            reading.windows.len()
        );
        for window in &reading.windows {
            let remaining = window
                .remaining_percent
                .map_or_else(|| "-".to_owned(), |value| format!("{value}%"));
            println!("  {} · {remaining}", window.label);
        }
    }
}

/// Prints doctor findings.
pub fn print_doctor(lines: &[String], attention: bool) {
    for line in lines {
        println!("{line}");
    }
    if attention {
        println!("Doctor found issues that need attention.");
    } else {
        println!("Doctor checks passed.");
    }
}
