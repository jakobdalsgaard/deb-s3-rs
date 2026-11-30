use std::collections::BTreeMap;

/// Parse an RFC822-style control file into an ordered map of field name -> value.
/// Handles continuation lines (lines starting with whitespace).
pub fn parse_control(input: &str) -> BTreeMap<String, String> {
    let mut fields = BTreeMap::new();
    let mut current_key: Option<String> = None;
    let mut current_value = String::new();

    for line in input.lines() {
        if line.starts_with(' ') || line.starts_with('\t') {
            // Continuation line
            if current_key.is_some() {
                current_value.push('\n');
                current_value.push_str(line);
            }
        } else if let Some(colon_pos) = line.find(':') {
            // Save previous field
            if let Some(key) = current_key.take() {
                fields.insert(key, current_value.trim().to_string());
            }
            let key = line[..colon_pos].trim().to_string();
            let value = line[colon_pos + 1..].to_string();
            current_key = Some(key);
            current_value = value;
        }
    }

    // Save last field
    if let Some(key) = current_key {
        fields.insert(key, current_value.trim().to_string());
    }

    fields
}

/// Serialize fields back to RFC822 format (for Packages file entries).
pub fn serialize_control(fields: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    // Output Package first, then the rest alphabetically (BTreeMap handles ordering)
    if let Some(val) = fields.get("Package") {
        out.push_str(&format!("Package: {val}\n"));
    }
    for (key, value) in fields {
        if key == "Package" {
            continue;
        }
        if value.contains('\n') {
            out.push_str(&format!("{key}:{value}\n"));
        } else {
            out.push_str(&format!("{key}: {value}\n"));
        }
    }
    out
}

/// Parse a multi-paragraph control file (e.g. Packages file with multiple entries).
/// Each paragraph is separated by a blank line.
pub fn parse_paragraphs(input: &str) -> Vec<BTreeMap<String, String>> {
    let mut paragraphs = Vec::new();
    let mut current = String::new();

    for line in input.lines() {
        if line.trim().is_empty() {
            if !current.is_empty() {
                paragraphs.push(parse_control(&current));
                current.clear();
            }
        } else {
            current.push_str(line);
            current.push('\n');
        }
    }
    if !current.is_empty() {
        paragraphs.push(parse_control(&current));
    }

    paragraphs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple() {
        let input = "Package: hello\nVersion: 1.0\nArchitecture: amd64\n";
        let fields = parse_control(input);
        assert_eq!(fields.get("Package").unwrap(), "hello");
        assert_eq!(fields.get("Version").unwrap(), "1.0");
        assert_eq!(fields.get("Architecture").unwrap(), "amd64");
    }

    #[test]
    fn test_parse_continuation() {
        let input = "Package: hello\nDescription: A short desc\n More details here\n And more\n";
        let fields = parse_control(input);
        assert!(fields.get("Description").unwrap().contains("More details"));
    }

    #[test]
    fn test_parse_paragraphs() {
        let input = "Package: a\nVersion: 1\n\nPackage: b\nVersion: 2\n";
        let paras = parse_paragraphs(input);
        assert_eq!(paras.len(), 2);
        assert_eq!(paras[0].get("Package").unwrap(), "a");
        assert_eq!(paras[1].get("Package").unwrap(), "b");
    }
}
