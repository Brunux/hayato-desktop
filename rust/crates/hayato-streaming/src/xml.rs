//! Small XML helpers for UPnP descriptions and SOAP envelopes.
//!
//! The documents are machine-generated, shallow, and fixed-shape; matching
//! tags directly keeps the dependency footprint small. Every helper tolerates
//! whitespace around element names and attributes.

use std::collections::BTreeMap;

pub fn escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

pub fn unescape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let Some(end) = tail.find(';') else {
            out.push_str(tail);
            return out;
        };
        let entity = &tail[1..end];
        let replacement = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => {
                entity[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };
        if let Some(ch) = replacement {
            out.push(ch);
        } else {
            out.push_str(&tail[..=end]);
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Find the first `(open_start, open_end, close_start)` of `<tag ...>` where
/// `open_end` is just after `>` and `close_start` is the start of `</tag>`.
fn find_element(xml: &str, tag: &str) -> Option<(usize, usize, usize)> {
    let bytes = xml.as_bytes();
    let mut search_from = 0;
    while let Some(rel) = xml[search_from..].find('<') {
        let start = search_from + rel;
        let name_start = start + 1;
        let mut name_end = name_start;
        while name_end < bytes.len()
            && !matches!(bytes[name_end], b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/')
        {
            name_end += 1;
        }
        let name = &xml[name_start..name_end];
        let local = name.rsplit(':').next().unwrap_or(name);
        if local == tag {
            let gt_rel = xml[name_end..].find('>')?;
            let open_end = name_end + gt_rel + 1;
            if xml[name_end..open_end].ends_with("/>") {
                return Some((start, open_end, open_end));
            }
            let closing = format!("</{name}>");
            let close_start = xml[open_end..]
                .find(&closing)
                .map(|p| open_end + p)
                .or_else(|| {
                    let alt = format!("</{local}>");
                    xml[open_end..].find(&alt).map(|p| open_end + p)
                })?;
            return Some((start, open_end, close_start));
        }
        search_from = start + 1;
    }
    None
}

pub fn tag_value(xml: &str, tag: &str) -> Option<String> {
    let (_, open_end, close_start) = find_element(xml, tag)?;
    Some(unescape(xml[open_end..close_start].trim()))
}

pub fn blocks<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some((start, open_end, close_start)) = find_element(rest, tag) {
        found.push(&rest[open_end..close_start]);
        let next = if close_start > open_end {
            match rest[close_start..].find('>') {
                Some(gt) => close_start + gt + 1,
                None => rest.len(),
            }
        } else {
            open_end
        };
        if next <= start {
            break;
        }
        rest = &rest[next..];
    }
    found
}

/// Collect every leaf element (one whose content has no child markup) into a
/// map keyed by local name. Used for SOAP action responses.
pub fn leaf_tags(xml: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let bytes = xml.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let name_start = i + 1;
        if name_start >= bytes.len() || matches!(bytes[name_start], b'/' | b'?' | b'!') {
            i += 1;
            continue;
        }
        let mut name_end = name_start;
        while name_end < bytes.len()
            && !matches!(bytes[name_end], b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/')
        {
            name_end += 1;
        }
        let name = &xml[name_start..name_end];
        let Some(gt_rel) = xml[name_end..].find('>') else {
            break;
        };
        let open_end = name_end + gt_rel + 1;
        if xml[name_end..open_end].ends_with("/>") {
            i = open_end;
            continue;
        }
        let closing = format!("</{name}>");
        let Some(close_rel) = xml[open_end..].find(&closing) else {
            i = open_end;
            continue;
        };
        let close_start = open_end + close_rel;
        let content = &xml[open_end..close_start];
        if content.contains('<') {
            // A container: walk into it so its leaves are collected too.
            i = open_end;
            continue;
        }
        let local = name.rsplit(':').next().unwrap_or(name);
        map.insert(local.to_string(), unescape(content.trim()));
        i = close_start + closing.len();
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_and_unescapes_xml_special_characters() {
        let raw = "Tom & Jerry's <Movie> \"HD\"";
        let escaped = escape(raw);
        assert_eq!(
            escaped,
            "Tom &amp; Jerry&apos;s &lt;Movie&gt; &quot;HD&quot;"
        );
        assert_eq!(unescape(&escaped), raw);
        assert_eq!(unescape("A &#38; B &#x26; C"), "A & B & C");
    }

    #[test]
    fn reads_leaf_tags_and_namespaced_elements() {
        let xml = r#"<s:Envelope><s:Body><u:GetTransportInfoResponse xmlns:u="x"><CurrentTransportState>PLAYING</CurrentTransportState><Nested><Inner>1</Inner></Nested></u:GetTransportInfoResponse></s:Body></s:Envelope>"#;
        let tags = leaf_tags(xml);
        assert_eq!(tags.get("CurrentTransportState").unwrap(), "PLAYING");
        assert_eq!(tags.get("Inner").unwrap(), "1");
        assert_eq!(tag_value(xml, "CurrentTransportState").unwrap(), "PLAYING");
    }

    #[test]
    fn extracts_repeated_blocks() {
        let xml = "<serviceList><service><serviceType>a</serviceType><controlURL>/a</controlURL></service><service><serviceType>b</serviceType><controlURL>/b</controlURL></service></serviceList>";
        let found = blocks(xml, "service");
        assert_eq!(found.len(), 2);
        assert_eq!(tag_value(found[0], "controlURL").unwrap(), "/a");
        assert_eq!(tag_value(found[1], "serviceType").unwrap(), "b");

        let ns = "<ns:list><ns:service>one</ns:service><ns:service>two</ns:service></ns:list>";
        let ns_found = blocks(ns, "service");
        assert_eq!(ns_found, vec!["one", "two"]);
    }
}
