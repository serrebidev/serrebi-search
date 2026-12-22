mod gtk;
mod searx;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gio::prelude::*;
use wxdragon::id::ID_EXIT;
use wxdragon::prelude::*;

use searx::{Choices, Config, Engine, Hit, Request, Settings};

const ID_SETTINGS: Id = ID_HIGHEST + 1;
const ID_OPEN: Id = ID_HIGHEST + 2;
const ID_COPY: Id = ID_HIGHEST + 3;
/// The first browser; the others follow.
const ID_BROWSER: Id = ID_HIGHEST + 100;

struct App {
	frame: Frame,
	query: TextCtrl,
	kind: Choice,
	list: ListBox,
	more: Button,
	status: StatusBar,
	settings: RefCell<Settings>,
	types: RefCell<Vec<String>>,
	/// Empty until the instance names them.
	engines: RefCell<Vec<Engine>>,
	hits: RefCell<Vec<Hit>>,
	/// The last search, whose pages are asked for one after another.
	request: RefCell<Option<Request>>,
	/// Counts searches: an answer to anything but the last one is dropped.
	latest: Cell<u64>,
	/// The last page in the list, and the last one asked for.
	shown: Cell<u32>,
	asked: Cell<u32>,
	/// The user waits for the next page.
	wanted: Cell<bool>,
	/// The next page, when it came before the user wanted it.
	ahead: RefCell<Option<Vec<Hit>>>,
	/// The last page brought nothing: do not ask ahead again.
	ended: Cell<bool>,
}

thread_local! {
	static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

/// Does `work` in the window.
fn in_window(work: impl FnOnce(&Rc<App>) + Send + 'static) {
	call_after(Box::new(move || {
		if let Some(app) = APP.with_borrow(Clone::clone) {
			work(&app);
		}
	}));
	wake_up_idle();
}

/// Does `work` on its own thread, then `done` in the window.
fn background<T: Send + 'static>(
	work: impl FnOnce() -> T + Send + 'static,
	done: impl FnOnce(&Rc<App>, T) + Send + 'static,
) {
	std::thread::spawn(move || {
		let result = work();
		in_window(move |app| done(app, result));
	});
}

impl App {
	fn say(&self, text: &str) {
		self.status.set_status_text(text, 0);
	}

	/// Something the user has to hear: a window, which every screen reader reads.
	fn tell(&self, text: &str) {
		self.say(text);
		MessageDialog::builder(&self.frame, text, "Search")
			.build()
			.show_modal();
	}

	fn new_search(&self) {
		let query = self.query.get_value().trim().to_string();
		if query.is_empty() {
			self.query.set_focus();
			return;
		}
		let kind = self.kind.get_selection().unwrap_or(0) as usize;
		self.search(Request {
			instance: self.settings.borrow().instance.clone(),
			query,
			kind: self.types.borrow()[kind].clone(),
			page: 1,
			engines: self.engines.borrow().clone(),
			choices: self.settings.borrow().choices(),
		});
	}

	fn search(&self, request: Request) {
		self.latest.set(self.latest.get() + 1);
		*self.request.borrow_mut() = Some(request);
		self.shown.set(0);
		self.asked.set(0);
		self.wanted.set(true);
		self.ahead.take();
		self.say("Searching");
		self.fetch();
	}

	/// Asks for the page after the last one asked for.
	fn fetch(&self) {
		let Some(mut request) = self.request.borrow().clone() else {
			return;
		};
		let page = self.asked.get() + 1;
		self.asked.set(page);
		request.page = page;
		let number = self.latest.get();
		std::thread::spawn(move || {
			searx::search(&request, |answer, first| {
				in_window(move |app| {
					if app.latest.get() == number {
						app.arrived(answer, page, first);
					}
				});
			});
		});
	}

	fn more_results(&self) {
		self.wanted.set(true);
		let ahead = self.ahead.take();
		if let Some(hits) = ahead {
			return self.show(hits);
		}
		self.say("Searching");
		if self.asked.get() == self.shown.get() {
			self.fetch();
		}
	}

	/// Asks for the next page when the user comes near the end of the list.
	fn look_ahead(&self) {
		let near_end = self
			.list
			.get_selection()
			.is_some_and(|row| row as usize + 5 >= self.hits.borrow().len());
		let page = self.shown.get();
		if near_end && page > 0 && self.asked.get() == page && !self.ended.get() {
			self.fetch();
		}
	}

	/// Results of a page came in. `first` is false for those of its slow engines.
	fn arrived(&self, answer: Result<Vec<Hit>, String>, page: u32, first: bool) {
		let listed = page <= self.shown.get();
		match answer {
			Ok(hits) if first && self.wanted.get() => self.show(hits),
			Ok(hits) if first => *self.ahead.borrow_mut() = Some(hits),
			// The row the user reads stays where it is: these go to the end.
			Ok(hits) if listed => {
				self.add(hits);
				self.say(&format!("{} results", self.hits.borrow().len()));
			}
			Ok(hits) => {
				if let Some(ahead) = self.ahead.borrow_mut().as_mut() {
					ahead.extend(hits);
				}
			}
			Err(error) if first => {
				self.asked.set(page - 1);
				self.ended.set(true);
				if self.wanted.replace(false) {
					self.tell(&error);
				}
			}
			Err(_) if listed => self.say(&format!(
				"{} results. The slower engines did not answer.",
				self.hits.borrow().len()
			)),
			Err(_) => {}
		}
	}

	/// Puts results at the end of the list, and says how many were new.
	fn add(&self, mut new: Vec<Hit>) -> usize {
		// Pages overlap.
		new.retain(|hit| !self.hits.borrow().iter().any(|old| old.url == hit.url));
		let lines: Vec<String> = new.iter().map(Hit::line).collect();
		self.hits.borrow_mut().extend(new);
		self.list
			.append_items(&lines.iter().map(String::as_str).collect::<Vec<_>>());
		lines.len()
	}

	/// Shows the next page and goes to its first result.
	fn show(&self, hits: Vec<Hit>) {
		self.wanted.set(false);
		self.shown.set(self.shown.get() + 1);
		if self.shown.get() == 1 {
			self.hits.borrow_mut().clear();
			self.list.clear();
		}
		let first = self.hits.borrow().len();
		let added = self.add(hits);
		self.ended.set(added == 0);
		self.more.enable(first + added > 0);
		if added == 0 {
			return self.tell(if first == 0 {
				"No results"
			} else {
				"No more results"
			});
		}
		self.say(&format!("{} results", first + added));
		gtk::go_to_row(&self.list, first);
		self.list.set_focus();
	}

	fn selected_url(&self) -> Option<String> {
		let row = self.list.get_selection()? as usize;
		self.hits.borrow().get(row).map(|hit| hit.url.clone())
	}

	/// Opens the selected result, in the default browser when none is given.
	fn open(&self, browser: Option<&gio::AppInfo>) {
		let Some(url) = self.selected_url() else {
			return;
		};
		let context = gtk::launch_context();
		let opened = match browser {
			Some(browser) => browser.launch_uris(&[&url], Some(&context)),
			None => gio::AppInfo::launch_default_for_uri(&url, Some(&context)),
		};
		if let Err(error) = opened {
			self.tell(&format!("The browser did not open: {error}."));
		}
	}

	fn copy(&self) {
		let Some(url) = self.selected_url() else {
			return;
		};
		let clipboard = Clipboard::get();
		// It opens the clipboard itself; wxGTK refuses to open it twice.
		if clipboard.set_text(&url) {
			// Hands the text over, so it outlives this window.
			clipboard.flush();
			self.say("URL copied");
		} else {
			self.tell("The URL was not copied.");
		}
	}

	fn result_menu(&self) {
		if self.selected_url().is_none() {
			return;
		}
		let browsers: Vec<gio::AppInfo> = gio::AppInfo::all_for_type("x-scheme-handler/https")
			.into_iter()
			.filter(|browser| browser.should_show())
			.collect();
		let chosen = Rc::new(Cell::new(0));
		let catch = |menu: &Menu| {
			let chosen = chosen.clone();
			menu.on_selected(move |event| {
				event.event.skip(false);
				chosen.set(event.get_id());
			});
		};
		let submenu = Menu::builder().build();
		catch(&submenu);
		for (id, browser) in (ID_BROWSER..).zip(&browsers) {
			submenu.append(id, &browser.name().replace('&', "&&"), "", ItemKind::Normal);
		}
		let mut menu = Menu::builder()
			.append_item(ID_OPEN, "&Open", "")
			.append_item(ID_COPY, "&Copy URL", "")
			.build();
		catch(&menu);
		menu.append_submenu(submenu, "Open in &browser", "");
		self.list.popup_menu(&mut menu, None);
		match chosen.get() {
			ID_OPEN => self.open(None),
			ID_COPY => self.copy(),
			id => {
				if let Some(browser) = usize::try_from(id - ID_BROWSER)
					.ok()
					.and_then(|i| browsers.get(i))
				{
					self.open(Some(browser));
				}
			}
		}
	}

	/// Fills the list of types, keeping the chosen one when it is still there.
	fn set_types(&self, types: Vec<String>) {
		if *self.types.borrow() == types {
			return;
		}
		let chosen = self
			.kind
			.get_selection()
			.and_then(|i| self.types.borrow().get(i as usize).cloned());
		self.kind.clear();
		for kind in &types {
			self.kind.append(&searx::type_label(kind));
		}
		let at = types
			.iter()
			.position(|t| Some(t) == chosen.as_ref())
			.unwrap_or(0);
		self.kind.set_selection(at as u32);
		*self.types.borrow_mut() = types;
	}

	fn set_config(&self, config: Config) {
		self.set_types(config.types);
		*self.engines.borrow_mut() = config.engines;
	}

	/// The Settings window: the engines of this instance, and the address of another.
	fn change_settings(&self) {
		let engines = self.engines.borrow().clone();
		let choices = self.settings.borrow().choices();
		let current = self.settings.borrow().instance.clone();
		let dialog = Dialog::builder(&self.frame, "Settings").build();
		let address_label = StaticText::builder(&dialog)
			.with_label("&Address of the SearXNG instance")
			.build();
		let address = ComboBox::builder(&dialog).build();
		for instance in &self.settings.borrow().instances {
			address.append(instance);
		}
		address.set_value(&current);
		let list_label = StaticText::builder(&dialog)
			.with_label("&Engines, Space turns one on or off")
			.build();
		let list = CheckListBox::builder(&dialog)
			.with_size(Size::new(500, 300))
			.build();
		gtk::name_list(&list, c"Engines");
		for (row, engine) in (0..).zip(&engines) {
			list.append(&format!(
				"{}: {}",
				engine.name,
				engine.categories.join(", ")
			));
			list.check(row, *choices.get(&engine.name).unwrap_or(&engine.enabled));
		}
		if !engines.is_empty() {
			gtk::go_to_row(&list, 0);
		}
		let ok = Button::builder(&dialog)
			.with_id(ID_OK)
			.with_label("OK")
			.build();
		let cancel = Button::builder(&dialog)
			.with_id(ID_CANCEL)
			.with_label("Cancel")
			.build();
		ok.set_default();
		let buttons = BoxSizer::builder(Orientation::Horizontal).build();
		buttons.add(&ok, 0, SizerFlag::All, 5);
		buttons.add(&cancel, 0, SizerFlag::All, 5);
		let sizer = BoxSizer::builder(Orientation::Vertical).build();
		sizer.add(&address_label, 0, SizerFlag::All, 5);
		sizer.add(&address, 0, SizerFlag::Expand | SizerFlag::All, 5);
		sizer.add(&list_label, 0, SizerFlag::All, 5);
		sizer.add(&list, 1, SizerFlag::Expand | SizerFlag::All, 5);
		sizer.add_sizer(&buttons, 0, SizerFlag::All, 5);
		dialog.set_sizer_and_fit(sizer, true);
		address.set_focus();
		let accepted = dialog.show_modal() == ID_OK;
		let typed = address.get_value();
		let changed: Choices = (0..)
			.zip(&engines)
			.map(|(row, engine)| (engine, list.is_checked(row)))
			.filter(|(engine, on)| *on != engine.enabled)
			.map(|(engine, on)| (engine.name.clone(), on))
			.collect();
		dialog.destroy();
		if !accepted {
			return;
		}
		// Without a list of engines there was nothing to choose, so the old choices stay.
		if !engines.is_empty() && changed != choices {
			let saved = {
				let mut settings = self.settings.borrow_mut();
				settings.engines.insert(current.clone(), changed);
				settings.save()
			};
			match saved {
				Ok(()) => self.say("Settings saved"),
				Err(error) => self.tell(&format!("The settings were not saved: {error}.")),
			}
		}
		match searx::clean_instance(&typed) {
			None => self.tell("That is not a web address. The instance was not changed."),
			Some(instance) if instance != current => self.switch_to(instance),
			Some(_) => {}
		}
	}

	/// Changes the instance once the new one answers.
	fn switch_to(&self, instance: String) {
		self.say("Checking the instance");
		background(
			move || (searx::config(&instance), instance),
			|app, (config, instance)| match config {
				Ok(config) => {
					app.set_config(config);
					let saved = app.settings.borrow_mut().use_instance(instance.clone());
					app.tell(&match saved {
						Ok(()) => format!("Now searching with {instance}"),
						Err(error) => format!(
							"Searching with {instance} until you close Search. It was not saved: {error}."
						),
					});
				}
				Err(error) => app.tell(&format!("{error} The instance was not changed.")),
			},
		);
	}
}

fn build() -> Rc<App> {
	let frame = Frame::builder()
		.with_title("Search")
		.with_size(Size::new(900, 600))
		.build();
	let file = Menu::builder()
		.append_item(ID_SETTINGS, "&Settings...\tCtrl+,", "")
		.append_item(ID_EXIT, "&Quit\tCtrl+Q", "")
		.build();
	frame.set_menu_bar(MenuBar::builder().append(file, "&File").build());
	let panel = Panel::builder(&frame).build();
	// Each label comes right before its control: that is how wx ties them together.
	let query_label = StaticText::builder(&panel)
		.with_label("&Search for")
		.build();
	let query = TextCtrl::builder(&panel)
		.with_style(TextCtrlStyle::ProcessEnter)
		.build();
	let kind_label = StaticText::builder(&panel).with_label("&Type").build();
	let kind = Choice::builder(&panel).build();
	// Never the default button: wx presses that too when Enter opens a result.
	let go = Button::builder(&panel).with_label("S&earch").build();
	let list_label = StaticText::builder(&panel).with_label("&Results").build();
	let list = ListBox::builder(&panel).build();
	gtk::name_list(&list, c"Results");
	let more = Button::builder(&panel).with_label("&More results").build();
	more.enable(false);
	let status = StatusBar::builder(&frame).build();

	let sizer = BoxSizer::builder(Orientation::Vertical).build();
	sizer.add(&query_label, 0, SizerFlag::All, 5);
	sizer.add(&query, 0, SizerFlag::Expand | SizerFlag::All, 5);
	sizer.add(&kind_label, 0, SizerFlag::All, 5);
	sizer.add(&kind, 0, SizerFlag::All, 5);
	sizer.add(&go, 0, SizerFlag::All, 5);
	sizer.add(&list_label, 0, SizerFlag::All, 5);
	sizer.add(&list, 1, SizerFlag::Expand | SizerFlag::All, 5);
	sizer.add(&more, 0, SizerFlag::All, 5);
	panel.set_sizer(sizer, true);

	let app = Rc::new(App {
		frame,
		query,
		kind,
		list,
		more,
		status,
		settings: RefCell::new(Settings::load()),
		types: RefCell::default(),
		engines: RefCell::default(),
		hits: RefCell::default(),
		request: RefCell::default(),
		latest: Cell::default(),
		shown: Cell::default(),
		asked: Cell::default(),
		wanted: Cell::default(),
		ahead: RefCell::default(),
		ended: Cell::default(),
	});
	// What the instance offered last time, until it answers.
	let known = searx::known_config(&app.settings.borrow().instance);
	match known {
		Some(config) => app.set_config(config),
		None => app.set_types(searx::default_types()),
	}

	let a = app.clone();
	query.on_text_enter(move |_| a.new_search());
	let a = app.clone();
	query.on_text_changed(move |_| {
		if searx::is_cold() {
			let instance = a.settings.borrow().instance.clone();
			std::thread::spawn(move || searx::connect(&instance));
		}
	});
	let a = app.clone();
	go.on_click(move |_| a.new_search());
	let a = app.clone();
	more.on_click(move |_| a.more_results());
	let a = app.clone();
	list.on_selection_changed(move |_| a.look_ahead());
	let a = app.clone();
	list.on_item_double_clicked(move |_| a.open(None));
	let a = app.clone();
	list.bind_internal(EventType::CONTEXT_MENU, move |_| a.result_menu());
	let a = app.clone();
	frame.on_menu(move |event| match event.get_id() {
		ID_SETTINGS => a.change_settings(),
		ID_EXIT => a.frame.close(false),
		_ => event.skip(true),
	});
	app
}

fn main() {
	let _ = wxdragon::main(|_| {
		let app = build();
		APP.set(Some(app.clone()));
		app.frame.show(true);
		app.query.set_focus();
		// `serrebi-search words to find` searches right away.
		let words = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
		if !words.is_empty() {
			app.query.set_value(&words);
			app.new_search();
		}
		let instance = app.settings.borrow().instance.clone();
		background(
			move || searx::config(&instance),
			// Without an answer the usual types stay; a search will say what is wrong.
			|app, config| {
				if let Ok(config) = config {
					app.set_config(config);
				}
			},
		);
	});
}
