use std::sync::OnceLock;

use regex::Regex;

pub fn normalize_filters(markup: &str) -> Result<String, String> {
    if !markup.contains("<filter") {
        return Ok(markup.to_string());
    }
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?s)(<filter\b[^>]*>)(.*?)(</filter>)").unwrap());
    let mut out = String::with_capacity(markup.len());
    let mut last = 0;
    for cap in re.captures_iter(markup) {
        let m = cap.get(0).unwrap();
        out.push_str(&markup[last..m.start()]);
        let open = &cap[1];
        let body = &cap[2];
        let close = &cap[3];
        if !body.contains(r#"operator="arithmetic""#) {
            out.push_str(m.as_str());
        } else {
            if !body.contains(r#"in="SourceAlpha""#) || body.contains("nsh-alpha") {
                return Err(
                    "unexpected arithmetic filter inputs; inspect native compatibility".to_string(),
                );
            }
            let padded = r#"<feFlood flood-opacity="0" result="nsh-clear"/><feComposite in="SourceAlpha" in2="nsh-clear" operator="over" result="nsh-alpha"/>"#;
            out.push_str(open);
            out.push_str(padded);
            out.push_str(&body.replace(r#"in="SourceAlpha""#, r#"in="nsh-alpha""#));
            out.push_str(close);
        }
        last = m.end();
    }
    out.push_str(&markup[last..]);
    Ok(out)
}
