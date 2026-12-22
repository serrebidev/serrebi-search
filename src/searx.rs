//! Talking to a SearXNG instance, and the saved choice of instance.

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DEFAULT_INSTANCE: &str = "https://search.serrebiradio.com";

/// The tabs every SearXNG has, in its own order. Used until the instance names its types.
const TABS: [&str; 10] = [
	"general",
	"images",
	"videos",
	"news",
	"map",
	"music",
	"it",
	"science",
	"files",
	"social media",
];

pub struct Hit {
	title: String,
	description: String,
	pub url: String,
}

impl Hit {
	/// What the list says: name, description, address.
	pub fn line(&self) -> String {
		[&self.title, &self.description, &self.url]
			.into_iter()
			.filter(|part| !part.is_empty())
			.map(|part| part.trim_end_matches('.'))
			.collect::<Vec<_>>()
			.join(". ")
	}
}

#[derive(Clone, PartialEq)]
pub struct Request {
	pub instance: String,
	pub query: String,
	pub kind: String,
	pub page: u32,
}

/// One line of text: no line breaks, control characters or runs of spaces.
fn tidy(value: &Value) -> String {
	value
		.as_str()
		.unwrap_or_default()
		.replace(char::is_control, " ")
		.split_whitespace()
		.collect::<Vec<_>>()
		.join(" ")
}

fn parse_hits(body: &str) -> Option<Vec<Hit>> {
	let body: Value = serde_json::from_str(body).ok()?;
	let hits = body["results"].as_array()?.iter().filter_map(|result| {
		let url = tidy(&result["url"]);
		// The address goes to whatever program is registered for it: web pages only.
		if !url.starts_with("https://") && !url.starts_with("http://") {
			return None;
		}
		Some(Hit {
			title: tidy(&result["title"]),
			description: tidy(&result["content"]),
			url,
		})
	});
	Some(hits.collect())
}

pub fn default_types() -> Vec<String> {
	TABS.map(String::from).to_vec()
}

/// Every type the instance has: the usual tabs first, then the rest by name.
fn parse_types(body: &str) -> Option<Vec<String>> {
	let body: Value = serde_json::from_str(body).ok()?;
	let mut types: Vec<String> = body["categories"]
		.as_array()?
		.iter()
		.filter_map(|c| c.as_str().map(String::from))
		.collect();
	types.sort_by_key(|t| {
		(
			TABS.iter().position(|tab| tab == t).unwrap_or(TABS.len()),
			t.clone(),
		)
	});
	(!types.is_empty()).then_some(types)
}

/// How a type is shown: "it" is IT, "social media" is Social media.
pub fn type_label(kind: &str) -> String {
	if kind == "it" {
		return "IT".into();
	}
	let mut chars = kind.chars();
	chars
		.next()
		.map(|first| first.to_uppercase().chain(chars).collect())
		.unwrap_or_default()
}

/// The address of an instance as typed or pasted, or None when it isn't one.
pub fn clean_instance(typed: &str) -> Option<String> {
	let typed = typed.trim();
	let full = if typed.contains("://") {
		typed.to_string()
	} else {
		format!("https://{typed}")
	};
	let uri: ureq::http::Uri = full.parse().ok()?;
	let scheme = uri
		.scheme_str()
		.filter(|s| matches!(*s, "http" | "https"))?;
	let authority = uri.authority().filter(|a| !a.host().is_empty())?;
	let path = uri.path().trim_end_matches('/');
	let path = path.strip_suffix("/search").unwrap_or(path);
	Some(format!("{scheme}://{authority}{path}"))
}

fn get(url: &str, query: &[(&str, &str)]) -> Result<String, String> {
	let agent: ureq::Agent = ureq::Agent::config_builder()
		.timeout_global(Some(Duration::from_secs(30)))
		.user_agent(concat!("SerrebiSearch/", env!("CARGO_PKG_VERSION")))
		.build()
		.into();
	agent
		.get(url)
		.query_pairs(query.iter().copied())
		.call()
		.and_then(|mut response| response.body_mut().read_to_string())
		.map_err(|error| match error {
			ureq::Error::StatusCode(403) => {
				"This instance does not let apps search. Its owner has to turn on the JSON format."
					.into()
			}
			ureq::Error::StatusCode(429) => {
				"This instance says there were too many searches. Try again later.".into()
			}
			ureq::Error::StatusCode(code) => format!("The instance answered with error {code}."),
			error => format!("The instance could not be reached: {error}."),
		})
}

const NOT_SEARXNG: &str = "This address does not answer like a SearXNG instance.";

pub fn search(request: &Request) -> Result<Vec<Hit>, String> {
	let body = get(
		&format!("{}/search", request.instance),
		&[
			("q", &request.query),
			("categories", &request.kind),
			("pageno", &request.page.to_string()),
			("format", "json"),
		],
	)?;
	parse_hits(&body).ok_or_else(|| NOT_SEARXNG.into())
}

pub fn types(instance: &str) -> Result<Vec<String>, String> {
	parse_types(&get(&format!("{instance}/config"), &[])?).ok_or_else(|| NOT_SEARXNG.into())
}

#[derive(Serialize, Deserialize)]
pub struct Settings {
	pub instance: String,
	/// Every instance used so far, for the list in the Instance window.
	pub instances: Vec<String>,
}

impl Default for Settings {
	fn default() -> Self {
		Self {
			instance: DEFAULT_INSTANCE.into(),
			instances: vec![DEFAULT_INSTANCE.into()],
		}
	}
}

impl Settings {
	fn path() -> Option<PathBuf> {
		Some(dirs::config_dir()?.join("serrebi-search/settings.json"))
	}

	pub fn load() -> Self {
		Self::path()
			.and_then(|path| std::fs::read_to_string(path).ok())
			.and_then(|text| serde_json::from_str(&text).ok())
			.unwrap_or_default()
	}

	pub fn use_instance(&mut self, instance: String) -> std::io::Result<()> {
		if !self.instances.contains(&instance) {
			self.instances.push(instance.clone());
		}
		self.instance = instance;
		let path = Self::path().ok_or(std::io::ErrorKind::NotFound)?;
		if let Some(folder) = path.parent() {
			std::fs::create_dir_all(folder)?;
		}
		std::fs::write(path, serde_json::to_string_pretty(self)?)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_result_reads_name_description_address() {
		let hits = parse_hits(
			r#"{"results": [
				{"title": "Orca", "content": "A screen\n reader.", "url": "https://orca.gnome.org/"},
				{"title": "No text", "content": null, "url": "http://example.com"},
				{"title": "Not a web page", "url": "file:///etc/passwd"},
				{"title": "No address", "url": null}
			]}"#,
		)
		.unwrap();
		let lines: Vec<String> = hits.iter().map(Hit::line).collect();
		assert_eq!(
			lines,
			[
				"Orca. A screen reader. https://orca.gnome.org/",
				"No text. http://example.com"
			]
		);
		assert!(parse_hits("<html>").is_none());
		assert!(parse_hits("{}").is_none());
	}

	#[test]
	fn types_start_with_the_usual_tabs() {
		let types =
			parse_types(r#"{"categories": ["web", "it", "books", "files", "general"]}"#).unwrap();
		assert_eq!(types, ["general", "it", "files", "books", "web"]);
		assert_eq!(type_label("it"), "IT");
		assert_eq!(type_label("social media"), "Social media");
	}

	#[test]
	fn instance_addresses() {
		for (typed, clean) in [
			(" search.example.com ", Some("https://search.example.com")),
			(
				"https://example.com/searx/",
				Some("https://example.com/searx"),
			),
			(
				"https://example.com/search?q=cats",
				Some("https://example.com"),
			),
			("http://127.0.0.1:8080", Some("http://127.0.0.1:8080")),
			("ftp://example.com", None),
			("two words", None),
			("", None),
		] {
			assert_eq!(clean_instance(typed).as_deref(), clean, "{typed:?}");
		}
	}
}
