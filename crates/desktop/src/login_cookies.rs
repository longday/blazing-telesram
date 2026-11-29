//! The cookies a sign-in produces and the pure rules about them, independent of the web view that
//! reads them: the sign-in window (`login.rs`) and the sign-in helper process share them.

use serde::{Deserialize, Serialize};

const SESSION_COOKIE: &str = "Session_id";
const SESSION_DOMAIN: &str = "yandex.ru";

/// One cookie as the web view reports it. `Serialize`/`Deserialize` carry it over the helper's
/// stdout line; `Debug` never prints the value.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct LoginCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub expires_unix: Option<i64>,
    pub secure: bool,
    pub http_only: bool,
}

/// Never prints the value: it is a credential.
impl std::fmt::Debug for LoginCookie {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoginCookie")
            .field("name", &self.name)
            .field("value", &"<redacted>")
            .field("domain", &self.domain)
            .field("path", &self.path)
            .field("expires_unix", &self.expires_unix)
            .field("secure", &self.secure)
            .field("http_only", &self.http_only)
            .finish()
    }
}

/// Missing domain becomes empty (WebKit always reports one), missing path `/`;
/// session cookies and unrepresentable dates have no expiry.
pub fn convert_cookie(c: &cookie::Cookie<'_>) -> LoginCookie {
    LoginCookie {
        name: c.name().to_owned(),
        value: c.value().to_owned(),
        domain: c.domain().unwrap_or_default().to_owned(),
        path: c.path().unwrap_or("/").to_owned(),
        expires_unix: match c.expires() {
            Some(cookie::Expiration::DateTime(at)) => Some(at.unix_timestamp()),
            _ => None,
        },
        secure: c.secure().unwrap_or(false),
        http_only: c.http_only().unwrap_or(false),
    }
}

pub fn has_session(cookies: &[LoginCookie]) -> bool {
    cookies.iter().any(|c| {
        let domain = c.domain.trim_start_matches('.');
        c.name == SESSION_COOKIE
            && !c.value.is_empty()
            && (domain == SESSION_DOMAIN || domain.ends_with(".yandex.ru"))
    })
}

#[cfg(any(target_os = "macos", test))]
/// Scheme and host only: paths and queries of sign-in URLs may carry tokens.
pub fn origin(url: &str) -> &str {
    let after_scheme = url.find("://").map_or(0, |i| i + 3);
    let end = url[after_scheme..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |i| after_scheme + i);
    &url[..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use cookie::{Cookie, Expiration, time::OffsetDateTime};

    #[test]
    fn converts_all_attributes() {
        let at = OffsetDateTime::from_unix_timestamp(1_900_000_000).unwrap();
        let c = Cookie::build(("Session_id", "v"))
            .domain(".yandex.ru")
            .path("/x")
            .expires(Expiration::DateTime(at))
            .secure(true)
            .http_only(true)
            .build();
        assert_eq!(
            convert_cookie(&c),
            LoginCookie {
                name: "Session_id".into(),
                value: "v".into(),
                // The cookie crate strips the leading dot of a domain attribute.
                domain: "yandex.ru".into(),
                path: "/x".into(),
                expires_unix: Some(1_900_000_000),
                secure: true,
                http_only: true,
            }
        );
    }

    #[test]
    fn missing_attributes_get_defaults() {
        let c = convert_cookie(&Cookie::new("a", "b"));
        assert_eq!(c.domain, "");
        assert_eq!(c.path, "/");
        assert_eq!(c.expires_unix, None);
        assert!(!c.secure && !c.http_only);
    }

    #[test]
    fn session_expiry_has_no_timestamp() {
        let c = Cookie::build(("a", "b"))
            .expires(Expiration::Session)
            .build();
        assert_eq!(convert_cookie(&c).expires_unix, None);
    }

    fn cookie(name: &str, value: &str, domain: &str) -> LoginCookie {
        convert_cookie(
            &Cookie::build((name.to_owned(), value.to_owned()))
                .domain(domain.to_owned())
                .build(),
        )
    }

    #[test]
    fn detects_non_empty_session_on_yandex_domain() {
        assert!(has_session(&[cookie("Session_id", "x", ".yandex.ru")]));
        assert!(has_session(&[cookie("Session_id", "x", "yandex.ru")]));
        assert!(!has_session(&[cookie("Session_id", "", ".yandex.ru")]));
        assert!(!has_session(&[cookie("sessionid2", "x", ".yandex.ru")]));
        assert!(!has_session(&[cookie("Session_id", "x", ".example.com")]));
        assert!(!has_session(&[cookie("Session_id", "x", ".notyandex.ru")]));
    }

    #[test]
    fn origin_drops_path_and_query() {
        assert_eq!(
            origin("https://passport.yandex.ru/auth?retpath=x&token=t"),
            "https://passport.yandex.ru"
        );
        assert_eq!(
            origin("https://sso.yandex.ru#frag"),
            "https://sso.yandex.ru"
        );
        assert_eq!(origin("about:blank"), "about:blank");
    }

    fn sample() -> LoginCookie {
        LoginCookie {
            name: "Session_id".into(),
            value: "s3cret-value".into(),
            domain: "yandex.ru".into(),
            path: "/".into(),
            expires_unix: Some(1_900_000_000),
            secure: true,
            http_only: false,
        }
    }

    #[test]
    fn a_cookie_round_trips_through_one_json_line() {
        let cookies = vec![
            sample(),
            LoginCookie {
                expires_unix: None,
                ..sample()
            },
        ];
        let line = serde_json::to_string(&cookies).unwrap();
        assert!(!line.contains('\n'), "one line");
        let back: Vec<LoginCookie> = serde_json::from_str(&line).unwrap();
        assert_eq!(back, cookies);
    }

    #[test]
    fn a_line_without_a_field_is_refused() {
        assert!(serde_json::from_str::<LoginCookie>(r#"{"name":"a"}"#).is_err());
    }

    #[test]
    fn debug_never_prints_the_value() {
        let text = format!("{:?} {:?}", sample(), vec![sample()]);
        assert!(!text.contains("s3cret-value"), "{text}");
        assert!(text.contains("<redacted>"));
    }
}
