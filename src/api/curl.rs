use super::Request;
use serde_json::Value;
use url::{Url, form_urlencoded};

impl Request {
    pub fn curl_command(&self) -> Result<String, &'static str> {
        if !http_token(self.method())
            || self.url().chars().any(char::is_control)
            || !Url::parse(self.url())
                .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
        {
            return Err("The request log does not include a valid HTTP method and URL.");
        }

        let body = self.request_body();
        let headers = self.request_headers().and_then(Value::as_object);
        let content_type = headers
            .into_iter()
            .flatten()
            .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
            .and_then(|(_, value)| header_values(value).first())
            .and_then(Value::as_str);
        let multipart = body.filter(|value| {
            value.get("type").and_then(Value::as_str) == Some("multipart/form-data")
                && value.get("files").is_some()
        });

        let mut command = String::from("curl --globoff");
        if self.method() == "HEAD" && body.is_none() {
            command.push_str(" --head");
        } else {
            argument(&mut command, "--request", self.method());
        }
        argument(&mut command, "--url", self.url());
        for (name, values) in headers.into_iter().flatten() {
            // Let cURL calculate framing for the body it actually sends.
            if name.eq_ignore_ascii_case("content-length")
                || name.eq_ignore_ascii_case("transfer-encoding")
                || (multipart.is_some() && name.eq_ignore_ascii_case("content-type"))
            {
                continue;
            }
            for value in header_values(values)
                .iter()
                .filter(|value| !value.is_null())
            {
                let value = text(value);
                if !http_token(name) || value.contains(['\r', '\n', '\0']) {
                    return Err("The request log contains an invalid HTTP header.");
                }
                let header = if value.is_empty() {
                    format!("{name};")
                } else {
                    format!("{name}: {value}")
                };
                argument(&mut command, "--header", &header);
            }
        }

        if let Some(form) = multipart {
            let files = form["files"].as_array().filter(|files| files.is_empty());
            if files.is_none() {
                return Err("The request log does not include the uploaded file contents.");
            }
            let fields = form["fields"]
                .as_object()
                .filter(|fields| !fields.is_empty())
                .ok_or("The request log does not include replayable multipart fields.")?;
            for (name, value) in fields {
                let value = text(value);
                if name.contains(['=', '\r', '\n', '\0']) || value.contains('\0') {
                    return Err("The request log contains an unsupported multipart field.");
                }
                argument(&mut command, "--form-string", &format!("{name}={value}"));
            }
        } else if let Some(body) = body {
            append_body(&mut command, body, content_type)?;
        }
        Ok(command)
    }
}

fn append_body(
    command: &mut String,
    body: &Value,
    content_type: Option<&str>,
) -> Result<(), &'static str> {
    let kind = body.get("type").and_then(Value::as_str);
    if kind == Some("binary") && body.get("length").is_some() {
        let data = body["base64"]
            .as_str()
            .filter(|data| {
                data.len().is_multiple_of(4)
                    && data
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"+/=".contains(&byte))
            })
            .ok_or("The request log does not include the binary payload.")?;
        if content_type.is_none() {
            argument(
                command,
                "--header",
                "Content-Type: application/octet-stream",
            );
        }
        argument(command, "--data-binary", "@-");
        command.insert_str(
            0,
            &format!("printf %s {} | base64 --decode | ", quote(data)),
        );
        return Ok(());
    }
    if kind == Some("file") && body.get("filename").is_some() && body.get("length").is_some() {
        return Err("The request log does not include the uploaded file contents.");
    }

    let mime = content_type
        .and_then(|value| value.split(';').next())
        .map(str::trim);
    let data = if body.is_object()
        && mime.is_some_and(|value| value.eq_ignore_ascii_case("application/x-www-form-urlencoded"))
    {
        let mut fields = Vec::new();
        form_fields(&mut fields, "", body);
        fields.join("&")
    } else {
        if !body.is_string() && content_type.is_none() {
            argument(command, "--header", "Content-Type: application/json");
        }
        text(body)
    };
    if data.contains('\0') {
        return Err(
            "The text payload contains a null byte that cannot be passed as a shell argument.",
        );
    }
    argument(command, "--data-raw", &data);
    Ok(())
}

fn form_fields(fields: &mut Vec<String>, key: &str, value: &Value) {
    let encode = |text: &str| form_urlencoded::byte_serialize(text.as_bytes()).collect::<String>();
    match value {
        Value::Object(values) => {
            for (name, value) in values {
                let name = encode(name);
                let key = if key.is_empty() {
                    name
                } else {
                    format!("{key}%5B{name}%5D")
                };
                form_fields(fields, &key, value);
            }
        }
        Value::Array(values) => {
            for (index, value) in values.iter().enumerate() {
                if value.is_array() || value.is_object() {
                    form_fields(fields, &format!("{key}%5B{index}%5D"), value);
                } else {
                    form_fields(fields, key, value);
                }
            }
        }
        Value::Null => fields.push(key.to_owned()),
        value => fields.push(format!("{key}={}", encode(&text(value)))),
    }
}

fn header_values(value: &Value) -> &[Value] {
    match value {
        Value::Array(values) => values,
        value => std::slice::from_ref(value),
    }
}

fn http_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
}

fn text(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

fn argument(command: &mut String, flag: &str, value: &str) {
    command.push(' ');
    command.push_str(flag);
    command.push(' ');
    command.push_str(&quote(value));
}

fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}
