use std::collections::{BTreeMap, HashSet};

use anyhow::Result;

use crate::cli::{GlobalOpts, ListArgs};
use crate::deb::version;
use crate::repo::manifest;
use crate::s3::client::S3Client;

struct Row<'a> {
    name: &'a str,
    version: &'a str,
    arch: &'a str,
    size: Option<u64>,
    filename: &'a str,
}

impl<'a> Row<'a> {
    fn from_entry(entry: &'a BTreeMap<String, String>) -> Self {
        let field = |k: &str| entry.get(k).map(|s| s.as_str()).unwrap_or("?");
        Row {
            name: field("Package"),
            version: field("Version"),
            arch: field("Architecture"),
            size: entry.get("Size").and_then(|s| s.parse().ok()),
            filename: field("Filename"),
        }
    }

    /// Basename of the pool path, e.g. "foo_1.0-1_amd64.deb".
    fn basename(&self) -> &str {
        self.filename.rsplit('/').next().unwrap_or(self.filename)
    }
}

pub async fn run(client: &S3Client, opts: &GlobalOpts, args: &ListArgs) -> Result<()> {
    let manifests =
        manifest::load_all_manifests(client, &opts.codename, &opts.component).await?;

    // "all" packages are present in every arch manifest; show each file once.
    let mut seen = HashSet::new();
    let mut rows: Vec<Row> = manifests
        .iter()
        .flat_map(|m| &m.entries)
        .map(Row::from_entry)
        .filter(|r| seen.insert((r.filename, r.name, r.version, r.arch)))
        .collect();

    if rows.is_empty() {
        eprintln!("No packages found in {}/{}", opts.codename, opts.component);
        return Ok(());
    }

    rows.sort_by(|a, b| {
        a.name
            .cmp(b.name)
            .then_with(|| version::compare(a.version, b.version))
            .then_with(|| a.arch.cmp(b.arch))
    });

    let fmt_size = |size: Option<u64>| match size {
        Some(n) if args.bytes => n.to_string(),
        Some(n) => human_size(n),
        None => "?".to_string(),
    };

    if args.long {
        let header = ["PACKAGE", "VERSION", "ARCH", "SIZE", "FILENAME"];
        let table: Vec<[String; 5]> = rows
            .iter()
            .map(|r| {
                [
                    r.name.to_string(),
                    r.version.to_string(),
                    r.arch.to_string(),
                    fmt_size(r.size),
                    r.filename.to_string(),
                ]
            })
            .collect();
        let mut widths = header.map(str::len);
        for row in &table {
            for (w, cell) in widths.iter_mut().zip(row) {
                *w = (*w).max(cell.len());
            }
        }
        let print_row = |cells: [&str; 5]| {
            println!(
                "{:<w0$}  {:<w1$}  {:<w2$}  {:>w3$}  {}",
                cells[0],
                cells[1],
                cells[2],
                cells[3],
                cells[4],
                w0 = widths[0],
                w1 = widths[1],
                w2 = widths[2],
                w3 = widths[3],
            );
        };
        print_row(header);
        for row in &table {
            print_row([&row[0], &row[1], &row[2], &row[3], &row[4]]);
        }
    } else {
        let sizes: Vec<String> = rows.iter().map(|r| fmt_size(r.size)).collect();
        let width = sizes.iter().map(String::len).max().unwrap_or(0);
        for (r, size) in rows.iter().zip(&sizes) {
            println!("{size:>width$}  {}", r.basename());
        }
    }

    let total: u64 = rows.iter().filter_map(|r| r.size).sum();
    eprintln!("{} packages, {} total", rows.len(), fmt_size(Some(total)));

    Ok(())
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use super::human_size;

    #[test]
    fn human_sizes() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1024), "1.0 KiB");
        assert_eq!(human_size(48_213_504), "46.0 MiB");
    }
}
