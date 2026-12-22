# Search

SearXNG client for SerrebiOS. Rust, wxDragon, Linux only. Screen reader first.

- `src/searx.rs` = HTTP, parsing, settings, unit tests. `src/main.rs` = window. `src/gtk.rs` = GTK calls wx lacks.
- Builds and tests run on GitHub runners: `gh workflow run release.yml -R serrebidev/serrebi-search -f dry_run=true`. Release: same without dry_run. Version comes from `Cargo.toml` + `Cargo.lock`, notes from `CHANGELOG.md`.
- `tools/ui-test.py` = keyboard + AT-SPI test, runs on Fedora 45 in the workflow.
- Never make a button the default: wxGTK presses it too when Enter opens a list row.
- wxListCtrl is drawn by wx on GTK, unreadable for Orca and Linda. Keep wxListBox.
- wx ties a label to the list's scrolled window, not the list, so Alt+letter lands on the frame around it: `gtk::name_list` fixes both.
- `ListBox::set_selection` leaves the keyboard cursor behind: use `gtk::go_to_row`.
- `Clipboard::set_text` opens the clipboard itself. Opening it first makes the copy fail on GTK.
- `searx::search` asks slow engines in a second request, learned from SearXNG's `Server-Timing` (`split`). It calls back twice; late results only go to the end of the list.
- Learned times, types and engines are in `~/.cache/serrebi-search/instances.json`. Never put searches in it.
- Engine choices go out as SearXNG's `engines=` list. `disabled_engines` ignores subcategories such as `web`.
- Only http and https results are kept: the address goes to the system's handler.
- DNF package `serrebi-web-search` (Fedora already has a `/usr/bin/search`) is built in SerrebiOS-Repo-DNF from the release tar.gz.
