//! Talking to a SearXNG instance, and the saved choice of instance.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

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
	/// The search engines that found it.
	engines: String,
}

impl Hit {
	/// What the list says: name, description, address, engines.
	pub fn line(&self) -> String {
		let mut line = [&self.title, &self.description, &self.url]
			.into_iter()
			.filter(|part| !part.is_empty())
			.map(|part| part.trim_end_matches('.'))
			.collect::<Vec<_>>()
			.join(". ");
		if !self.engines.is_empty() {
			line += &format!(". From {}", self.engines);
		}
		line
	}
}

/// An engine of the instance, as its /config describes it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Engine {
	pub name: String,
	pub categories: Vec<String>,
	/// Whether the instance uses it unless told otherwise.
	pub enabled: bool,
}

/// What an instance offers.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Config {
	pub types: Vec<String>,
	pub engines: Vec<Engine>,
}

/// The engines the user turned on or off, where that differs from the instance.
pub type Choices = BTreeMap<String, bool>;

/// What earlier searches taught about an instance. It holds no searches.
#[derive(Default, Serialize, Deserialize)]
struct Known {
	config: Config,
	/// The last times each engine took, in milliseconds.
	times: BTreeMap<String, Vec<u32>>,
	/// The engine behind the top results, by type.
	leaders: BTreeMap<String, String>,
}

impl Known {
	/// The middle one of an engine's last times, so one bad moment changes nothing.
	fn usual(&self, engine: &str) -> Option<u32> {
		let mut times = self.times.get(engine)?.clone();
		times.sort_unstable();
		times.get(times.len().checked_sub(1)? / 2).copied()
	}

	fn slowest(&self, engine: &str) -> Option<u32> {
		self.times.get(engine)?.iter().max().copied()
	}
}

/// By instance.
static KNOWN: LazyLock<Mutex<BTreeMap<String, Known>>> = LazyLock::new(|| {
	let saved = known_path().and_then(|path| std::fs::read_to_string(path).ok());
	Mutex::new(
		saved
			.and_then(|text| serde_json::from_str(&text).ok())
			.unwrap_or_default(),
	)
});

fn known_path() -> Option<PathBuf> {
	Some(dirs::cache_dir()?.join("serrebi-search/instances.json"))
}

fn with_known<T>(instance: &str, work: impl FnOnce(&mut Known) -> T) -> T {
	let mut all = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
	work(all.entry(instance.into()).or_default())
}

/// Keeps it for the next start. Only speed is lost when that fails.
fn save_known() {
	let all = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
	if let (Some(path), Ok(text)) = (known_path(), serde_json::to_string(&*all)) {
		let new = path.with_extension("new");
		let _ = path
			.parent()
			.map_or(Ok(()), std::fs::create_dir_all)
			.and_then(|()| std::fs::write(&new, text))
			.and_then(|()| std::fs::rename(&new, &path));
	}
}

/// What the instance offered last time.
pub fn known_config(instance: &str) -> Option<Config> {
	let config = with_known(instance, |known| known.config.clone());
	(!config.types.is_empty()).then_some(config)
}

#[derive(Clone)]
pub struct Request {
	pub instance: String,
	pub query: String,
	pub kind: String,
	pub page: u32,
	pub engines: Vec<Engine>,
	pub choices: Choices,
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
		let rest = url
			.strip_prefix("https://")
			.or_else(|| url.strip_prefix("http://"))?;
		// SearXNG turns a link relative to the engine's own site into http:///path, which leads nowhere.
		if rest.is_empty() || rest.starts_with('/') {
			return None;
		}
		Some(Hit {
			title: tidy(&result["title"]),
			description: tidy(&result["content"]),
			url,
			engines: result["engines"]
				.as_array()
				.map(|names| names.iter().map(tidy).collect::<Vec<_>>().join(", "))
				.unwrap_or_default(),
		})
	});
	Some(hits.collect())
}

/// The engines that gave no answer.
fn parse_unanswered(body: &str) -> Vec<String> {
	let body: Value = serde_json::from_str(body).unwrap_or_default();
	body["unresponsive_engines"]
		.as_array()
		.map(|engines| engines.iter().map(|engine| tidy(&engine[0])).collect())
		.unwrap_or_default()
}

pub fn default_types() -> Vec<String> {
	TABS.map(String::from).to_vec()
}

/// Every type and engine the instance has. The usual tabs come first, then the rest by name.
fn parse_config(body: &str) -> Option<Config> {
	let mut body: Value = serde_json::from_str(body).ok()?;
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
	let mut engines: Vec<Engine> = serde_json::from_value(body["engines"].take()).ok()?;
	engines.sort_by_key(|engine| engine.name.to_lowercase());
	(!types.is_empty()).then_some(Config { types, engines })
}

/// The engines that are on for this type.
fn engines_on<'a>(kind: &str, engines: &'a [Engine], choices: &Choices) -> Vec<&'a str> {
	engines
		.iter()
		.filter(|engine| engine.categories.iter().any(|c| c == kind))
		.filter(|e| *choices.get(&e.name).unwrap_or(&e.enabled))
		.map(|e| e.name.as_str())
		.collect()
}

/// Which engines to ask for this type. None leaves it to the instance: nothing was changed for it.
fn chosen_engines(kind: &str, engines: &[Engine], choices: &Choices) -> Option<String> {
	engines
		.iter()
		.any(|e| choices.contains_key(&e.name) && e.categories.iter().any(|c| c == kind))
		.then(|| engines_on(kind, engines, choices).join(","))
}

/// Splits the engines into the quick ones and the ones that would hold them up. None until a
/// search for this type has shown which are which. The engine behind the top results is always
/// among the quick ones, so the best results stay first. One late engine holds up its whole
/// group, so the others must have kept up with it every time.
fn split(kind: &str, on: &[&str], known: &Known) -> Option<(String, String)> {
	const WORTH_IT: u32 = 150;
	let leader = known.leaders.get(kind)?.as_str();
	if !on.contains(&leader) {
		return None;
	}
	let limit = known.usual(leader)? + WORTH_IT;
	let (quick, slow): (Vec<&str>, Vec<&str>) = on
		.iter()
		.copied()
		.partition(|e| *e == leader || known.slowest(e).is_some_and(|time| time <= limit));
	(!slow.is_empty()).then(|| (quick.join(","), slow.join(",")))
}

/// How long each engine took and how long the whole search took, from SearXNG's Server-Timing.
fn parse_times(header: &str) -> (Vec<(String, u32)>, u32) {
	let mut engines = Vec::new();
	let mut whole = 0;
	for item in header.split(',') {
		let Some((name, time)) = item.trim().split_once(";dur=") else {
			continue;
		};
		let time = time.parse::<f64>().unwrap_or_default() as u32;
		if name == "total" {
			whole = time;
		} else if let Some((_, engine)) = name
			.strip_prefix("total_")
			.and_then(|rest| rest.split_once('_'))
		{
			engines.push((engine.to_string(), time));
		}
	}
	(engines, whole)
}

/// The engine that found most of the first results.
fn leader(hits: &[Hit]) -> Option<String> {
	let mut found = BTreeMap::<&str, usize>::new();
	for engine in hits.iter().take(5).flat_map(|hit| hit.engines.split(", ")) {
		*found.entry(engine).or_default() += 1;
	}
	let (engine, _) = found.into_iter().max_by_key(|(_, times)| *times)?;
	(!engine.is_empty()).then(|| engine.to_string())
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

/// How long an open connection is kept for the next search. Web servers close it soon after.
const KEEP: Duration = Duration::from_secs(55);

/// One for the whole program: it keeps the connection open between searches.
static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
	ureq::Agent::config_builder()
		.timeout_global(Some(Duration::from_secs(30)))
		.max_idle_age(KEEP)
		.user_agent(concat!("SerrebiSearch/", env!("CARGO_PKG_VERSION")))
		.build()
		.into()
});

/// When the instance was last asked something.
static LAST_ASKED: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether the connection to the instance has probably closed. Says so once.
pub fn is_cold() -> bool {
	let mut last = LAST_ASKED.lock().unwrap_or_else(PoisonError::into_inner);
	let cold = last.is_none_or(|time| time.elapsed() > KEEP);
	if cold {
		*last = Some(Instant::now());
	}
	cold
}

/// Opens the connection while the user still types. What comes back does not matter.
pub fn connect(instance: &str) {
	let _ = get(&format!("{instance}/healthz"), &[]);
}

/// The answer, and its Server-Timing header.
fn get(url: &str, query: &[(&str, &str)]) -> Result<(String, String), String> {
	*LAST_ASKED.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
	AGENT
		.get(url)
		.query_pairs(query.iter().copied())
		.call()
		.and_then(|mut response| {
			let times = response
				.headers()
				.get("server-timing")
				.and_then(|value| value.to_str().ok())
				.unwrap_or_default()
				.to_string();
			Ok((response.body_mut().read_to_string()?, times))
		})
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

type Answer = Result<Vec<Hit>, String>;

/// Asks some engines, and remembers how long each took.
fn ask(request: &Request, which: (&str, &str), every_engine: bool) -> Answer {
	let (body, times) = get(
		&format!("{}/search", request.instance),
		&[
			("q", &request.query),
			which,
			("pageno", &request.page.to_string()),
			("format", "json"),
		],
	)?;
	let hits = parse_hits(&body).ok_or(NOT_SEARXNG)?;
	let (mut times, whole) = parse_times(&times);
	// An engine that never answered held up the whole search.
	times.extend(
		parse_unanswered(&body)
			.into_iter()
			.map(|name| (name, whole)),
	);
	with_known(&request.instance, |known| {
		for (engine, time) in times {
			let last = known.times.entry(engine).or_default();
			last.insert(0, time);
			last.truncate(5);
		}
		if let Some(leader) = leader(&hits).filter(|_| every_engine) {
			known.leaders.insert(request.kind.clone(), leader);
		}
	});
	Ok(hits)
}

/// Searches, and calls `show` with what was found. When some engines are known to be slow it
/// calls it twice: first with the results of the others, then, with false, with theirs.
pub fn search(request: &Request, mut show: impl FnMut(Answer, bool)) {
	// A search made before the instance named its engines still follows the user's choices.
	let fetched = if request.engines.is_empty() && !request.choices.is_empty() {
		match config(&request.instance) {
			Ok(config) => config.engines,
			Err(error) => return show(Err(error), true),
		}
	} else {
		request.engines.clone()
	};
	let on = engines_on(&request.kind, &fetched, &request.choices);
	let halves = with_known(&request.instance, |known| split(&request.kind, &on, known));
	if let Some((quick, slow)) = halves {
		std::thread::scope(|scope| {
			let late = scope.spawn(|| ask(request, ("engines", &slow), false));
			let early = ask(request, ("engines", &quick), false);
			let late = || late.join().unwrap_or_else(|_| Err(NOT_SEARXNG.into()));
			match early {
				Ok(hits) if !hits.is_empty() => {
					show(Ok(hits), true);
					show(late(), false);
				}
				Ok(_) => show(late(), true),
				Err(error) => show(
					late().ok().filter(|hits| !hits.is_empty()).ok_or(error),
					true,
				),
			}
		});
	} else {
		let answer = match chosen_engines(&request.kind, &fetched, &request.choices) {
			Some(names) if names.is_empty() => {
				Err("Every engine for this type is turned off in Settings.".into())
			}
			Some(names) => ask(request, ("engines", &names), true),
			None => ask(request, ("categories", &request.kind), true),
		};
		show(answer, true);
	}
	save_known();
}

pub fn config(instance: &str) -> Result<Config, String> {
	let (body, _) = get(&format!("{instance}/config"), &[])?;
	let config = parse_config(&body).ok_or(NOT_SEARXNG)?;
	with_known(instance, |known| known.config = config.clone());
	save_known();
	Ok(config)
}

#[derive(Serialize, Deserialize)]
pub struct Settings {
	pub instance: String,
	/// Every instance used so far, for the list in Settings.
	pub instances: Vec<String>,
	/// Engine choices, by instance.
	#[serde(default)]
	pub engines: BTreeMap<String, Choices>,
}

impl Default for Settings {
	fn default() -> Self {
		Self {
			instance: DEFAULT_INSTANCE.into(),
			instances: vec![DEFAULT_INSTANCE.into()],
			engines: BTreeMap::new(),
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
		self.save()
	}

	/// The choices for the instance in use.
	pub fn choices(&self) -> Choices {
		self.engines
			.get(&self.instance)
			.cloned()
			.unwrap_or_default()
	}

	pub fn save(&self) -> std::io::Result<()> {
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
				{"title": "Orca", "content": "A screen\n reader.", "url": "https://orca.gnome.org/",
					"engines": ["google", "brave"]},
				{"title": "No text", "content": null, "url": "http://example.com"},
				{"title": "Not a web page", "url": "file:///etc/passwd"},
				{"title": "No site", "url": "http:///go/v1/AVPNYzcg"},
				{"title": "No address", "url": null}
			]}"#,
		)
		.unwrap();
		let lines: Vec<String> = hits.iter().map(Hit::line).collect();
		assert_eq!(
			lines,
			[
				"Orca. A screen reader. https://orca.gnome.org/. From google, brave",
				"No text. http://example.com"
			]
		);
		assert!(parse_hits("<html>").is_none());
		assert!(parse_hits("{}").is_none());
	}

	#[test]
	fn types_start_with_the_usual_tabs() {
		let config = parse_config(
			r#"{"categories": ["web", "it", "books", "files", "general"], "engines": []}"#,
		)
		.unwrap();
		assert_eq!(config.types, ["general", "it", "files", "books", "web"]);
		assert_eq!(type_label("it"), "IT");
		assert_eq!(type_label("social media"), "Social media");
	}

	#[test]
	fn engine_choices() {
		let config = parse_config(
			r#"{"categories": ["general"], "engines": [
				{"name": "google", "categories": ["general", "web"], "enabled": true},
				{"name": "brave", "categories": ["general", "web"], "enabled": true},
				{"name": "mojeek", "categories": ["general", "web"], "enabled": false},
				{"name": "flickr", "categories": ["images"], "enabled": true}
			]}"#,
		)
		.unwrap();
		let ask = |kind, name: &str, on| {
			let choices = Choices::from([(name.to_string(), on)]);
			chosen_engines(kind, &config.engines, &choices)
		};
		assert_eq!(ask("web", "google", false).as_deref(), Some("brave"));
		assert_eq!(
			ask("general", "mojeek", true).as_deref(),
			Some("brave,google,mojeek")
		);
		assert_eq!(ask("images", "google", false), None);
		assert_eq!(ask("images", "flickr", false).as_deref(), Some(""));
	}

	#[test]
	fn slow_engines_are_asked_apart() {
		let (times, whole) = parse_times(
			"total;dur=2060.2, render;dur=0, total_0_wiby;dur=244.3, total_1_google images;dur=1445.8, load_0_wiby;dur=593.1",
		);
		assert_eq!(whole, 2060);
		assert_eq!(
			times,
			[
				("wiby".to_string(), 244),
				("google images".to_string(), 1445)
			]
		);
		assert_eq!(parse_times(""), (vec![], 0));
		assert_eq!(
			parse_unanswered(r#"{"unresponsive_engines": [["openlibrary", "timeout"]]}"#),
			["openlibrary"]
		);

		let on = ["wiby", "google", "duckduckgo", "wikipedia", "seznam", "new"];
		let mut known = Known::default();
		for (engine, times) in [
			("wiby", vec![200]),
			("google", vec![2000, 500, 510]),
			("duckduckgo", vec![600, 660]),
			("wikipedia", vec![300, 1700, 310]),
			("seznam", vec![900, 1200]),
		] {
			known.times.insert(engine.into(), times);
		}
		assert_eq!(split("general", &on, &known), None);
		known.leaders.insert("general".into(), "google".into());
		assert_eq!(
			split("general", &on, &known),
			Some((
				"wiby,google,duckduckgo".into(),
				"wikipedia,seznam,new".into()
			))
		);
		assert_eq!(split("general", &on[..3], &known), None);
		// The top results never come last, however slow their engine is.
		known.leaders.insert("general".into(), "seznam".into());
		assert_eq!(
			split("general", &on[2..5], &known).unwrap().0,
			"duckduckgo,seznam"
		);
		// The leader was turned off: ask everyone once to find the new one.
		assert_eq!(split("general", &on[..4], &known), None);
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
