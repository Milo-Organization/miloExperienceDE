//! Which servers belong together: "www.example.com" and "login.example.com" do, but
//! "one.co.uk" and "two.co.uk" do not.

/// In many countries, names like these come before the one that someone can have.
const COMMON: [&str; 16] = [
    "ac", "co", "com", "edu", "go", "gob", "gov", "mil", "ne", "net", "nhs", "nom", "or", "org",
    "plc", "sch",
];

/// Anybody can have a name below these, so every one of those stands for itself.
const SHARED: [&str; 30] = [
    "amazonaws.com",
    "azurestaticapps.net",
    "azurewebsites.net",
    "blogspot.com",
    "cloudfront.net",
    "codeberg.page",
    "deno.dev",
    "duckdns.org",
    "firebaseapp.com",
    "fly.dev",
    "github.io",
    "githubusercontent.com",
    "gitlab.io",
    "glitch.me",
    "googleusercontent.com",
    "herokuapp.com",
    "hf.space",
    "neocities.org",
    "netlify.app",
    "ngrok-free.app",
    "ngrok.io",
    "onrender.com",
    "pages.dev",
    "railway.app",
    "surge.sh",
    "ts.net",
    "vercel.app",
    "web.app",
    "windows.net",
    "workers.dev",
];

/// Is a host the same as this name, or below it?
pub fn is_in(host: &str, name: &str) -> bool {
    let start = host.strip_suffix(name);
    start.is_some_and(|start| start.is_empty() || start.ends_with('.'))
}

fn is_number(host: &str) -> bool {
    host.split('.').all(|part| part.parse::<u8>().is_ok())
}

/// The name that all servers of the same people share.
pub fn site(host: &str) -> &str {
    if is_number(host) || SHARED.iter().any(|shared| is_in(host, shared)) {
        return host;
    }
    let mut parts = host.rsplit('.');
    let (last, second) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let count = if last.len() == 2 && COMMON.contains(&second) {
        3
    } else {
        2
    };
    let mut dots = host.rmatch_indices('.').map(|(place, _)| place);
    dots.nth(count - 1).map_or(host, |place| &host[place + 1..])
}

/// May a server set cookies for all servers below this name?
pub fn may_share(name: &str) -> bool {
    let Some((_, rest)) = name.split_once('.') else {
        return false;
    };
    let is_common = rest.len() == 2 && COMMON.contains(&name.split('.').next().unwrap_or(""));
    !is_common && !is_number(name) && !SHARED.iter().any(|shared| is_in(name, shared))
}
