"""Drives the real window by keyboard and reads it the way a screen reader does.

Run it inside its own session, so it cannot touch your browser or settings:
    HOME=$(mktemp -d) dbus-run-session xvfb-run -a python3 tools/ui-test.py path/to/serrebi-search
Needs marco, mate-settings-daemon (its settings), xdotool, xclip, at-spi2-core and python3-gobject.
"""
import json
import os
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlparse

import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi

home = Path(os.environ["HOME"])
if (home / ".mozilla").exists() or (home / ".config/dconf").exists():
    sys.exit("HOME must be an empty folder")
asked = []


class Searx(BaseHTTPRequestHandler):
    """A small SearXNG. /closed has the JSON format off."""

    def do_GET(self):
        url = urlparse(self.path)
        query = {k: v[0] for k, v in parse_qs(url.query).items()}
        asked.append((url.path, query))
        if url.path == "/closed/search":
            return self.send_error(403)
        if url.path.endswith("/config"):
            body = {"categories": ["books", "images", "general"], "engines": [
                {"name": name, "categories": ["general"], "enabled": name != "gamma"}
                for name in ("gamma", "beta", "alpha")]}
        else:
            page = int(query["pageno"])
            body = {"results": [{"title": f"{query['q']} {page}{n}", "content": f"About {n}",
                                 "url": f"https://example.com/{page}{n}",
                                 "engines": ["alpha", "beta"]} for n in "ab"]}
        data = json.dumps(body).encode()
        self.send_response(200)
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_):
        pass


server = ThreadingHTTPServer(("127.0.0.1", 0), Searx)
threading.Thread(target=server.serve_forever, daemon=True).start()
base = f"http://127.0.0.1:{server.server_port}"

opened = home / "opened"
opened.touch()
script = home / "browser.sh"
script.write_text(f'#!/bin/sh\necho "$1 $2" >>{opened}\n')
script.chmod(0o755)
apps = home / ".local/share/applications"
apps.mkdir(parents=True)
for name in ("First", "Second"):
    (apps / f"{name}.desktop").write_text(
        f"[Desktop Entry]\nType=Application\nName={name} Browser\nExec={script} {name} %u\n"
        "MimeType=x-scheme-handler/https;x-scheme-handler/http;\n")
subprocess.run(["update-desktop-database", apps], check=True)
config = home / ".config"
(config / "serrebi-search").mkdir(parents=True)
(config / "mimeapps.list").write_text(
    "[Default Applications]\nx-scheme-handler/https=First.desktop\nx-scheme-handler/http=First.desktop\n")
settings = config / "serrebi-search/settings.json"
settings.write_text(json.dumps({"instance": base, "instances": [base]}))


def wait(what, probe, seconds=15):
    end = time.time() + seconds
    while time.time() < end:
        try:
            if found := probe():
                print("ok:", what, flush=True)
                return found
        except gi.repository.GLib.Error:
            pass  # the node went away while it was read
        time.sleep(0.2)
    focus = focused()
    for n in list(nodes())[-40:]:
        print(n.get_role_name(), repr(n.get_name()), n.get_state_set().contains(Atspi.StateType.CHECKED))
    sys.exit(f"FAILED: {what}. Focus: {focus and (focus.get_role_name(), spoken(focus))}. Asked: {asked[-3:]}")


def nodes(node=None):
    if node is None:
        desktop = Atspi.get_desktop(0)
        for i in range(desktop.get_child_count()):
            app = desktop.get_child_at_index(i)
            if app and app.get_name() == "serrebi-search":
                yield from nodes(app)
        return
    yield node
    for i in range(node.get_child_count()):
        if child := node.get_child_at_index(i):
            yield from nodes(child)


def focused():
    found = [n for n in nodes() if n.get_state_set().contains(Atspi.StateType.FOCUSED)]
    return found[-1] if found else None


def spoken(node):
    """The name, or the text of the label tied to the control, or the parent's for a combo box's button."""
    if node.get_name():
        return node.get_name()
    if node.get_role_name() == "table cell":  # the checkbox before the name: Linda reads the whole row
        return node.get_parent().get_child_at_index(node.get_index_in_parent() + 1).get_name()
    for relation in node.get_relation_set():
        if relation.get_relation_type() == Atspi.RelationType.LABELLED_BY:
            return relation.get_target(0).get_name()
    parent = node.get_parent()
    return spoken(parent) if parent and parent.get_role_name() == "combo box" else ""


def focus_says(text):
    wait(f"focus says {text!r}", lambda: (f := focused()) and text in spoken(f))


def shown(text):
    wait(f"window says {text!r}", lambda: any(text in (n.get_name() or "") for n in nodes()))


def key(*keys):
    for one in keys:
        subprocess.run(["xdotool", "key", one], check=True)
        time.sleep(0.4)


def enter_text(text):
    key("ctrl+a")
    subprocess.run(["xdotool", "type", "--delay", "30", text], check=True)
    key("Return")


def on():
    """Each engine in Settings, and whether its box is checked."""
    cells = [n for n in nodes() if n.get_role_name() == "table cell"
             and n.get_parent() and n.get_parent().get_name() == "Engines"]
    names = [n.get_name().split(":")[0] for n in cells if ": " in (n.get_name() or "")]
    boxes = [n.get_state_set().contains(Atspi.StateType.CHECKED) for n in cells if ": " not in (n.get_name() or "")]
    return dict(zip(names, boxes))


def last_search():
    return next((a for a in reversed(asked) if a[0].endswith("/search")), None)


manager = subprocess.Popen(["marco"], stderr=subprocess.DEVNULL)
time.sleep(2)
assert manager.poll() is None, "marco is not running"
app = subprocess.Popen([sys.argv[1]])
try:
    wait("the types were asked for", lambda: ("/config", {}) in asked)
    focus_says("Search for")
    enter_text("cats")
    focus_says("cats 1a. About a. https://example.com/1a. From alpha, beta")
    assert last_search()[1] == {"q": "cats", "categories": "general", "pageno": "1", "format": "json"}, last_search()

    key("Return")
    wait("Enter opens the default browser", lambda: opened.read_text() == "First https://example.com/1a\n")

    key("Down")
    focus_says("cats 1b")
    key("shift+F10", "Down", "Down", "Down", "Right")
    choice = wait("the submenu lists both browsers", lambda: sorted(
        n.get_name() for n in nodes() if n.get_name().endswith(" Browser")) == ["First Browser", "Second Browser"])
    selected = wait("a browser is selected", lambda: [
        n.get_name() for n in nodes() if n.get_name().endswith(" Browser")
        and n.get_state_set().contains(Atspi.StateType.SELECTED)])[0]
    if selected != "Second Browser":
        key("Down")
    key("Return")
    wait("the chosen browser opens", lambda: opened.read_text().endswith("Second https://example.com/1b\n"))
    focus_says("cats 1b")

    key("shift+F10", "c")
    wait("Copy URL", lambda: subprocess.run(["xclip", "-o", "-selection", "clipboard"], capture_output=True, text=True,
                                            timeout=5).stdout == "https://example.com/1b")

    key("alt+m")
    focus_says("cats 2a")
    key("Up")
    focus_says("cats 1b")

    key("alt+s")
    focus_says("Search for")
    key("alt+r")
    focus_says("cats 1b")

    # GTK gives the focus to a button inside the combo box that is not in the tree, so check the label and the keys.
    combo = next(n for n in nodes() if n.get_role_name() == "combo box")
    labels = [r.get_target(0).get_name() for r in combo.get_relation_set()
              if r.get_relation_type() == Atspi.RelationType.LABELLED_BY]
    assert labels == ["Type"], labels
    key("alt+t", "Down", "alt+e")
    wait("the type changes", lambda: last_search()[1]["categories"] == "images")
    focus_says("cats 1a")

    key("ctrl+comma")
    focus_says("Address of the SearXNG instance")
    key("alt+e")
    focus_says("alpha: general")
    wait("the boxes show the instance's choice", lambda: on() == {"alpha": True, "beta": True, "gamma": False})
    key("space", "Down", "Down")
    focus_says("gamma: general")
    key("space")
    wait("Space turns engines on and off", lambda: on() == {"alpha": False, "beta": True, "gamma": True})
    key("alt+a", "Return")
    wait("engine choices are saved", lambda: json.loads(settings.read_text()).get("engines")
         == {base: {"alpha": False, "gamma": True}})
    key("alt+t", "Up", "alt+s")
    enter_text("fish")
    wait("only the chosen engines are asked", lambda: last_search()[1] == {
        "q": "fish", "engines": "beta,gamma", "pageno": "1", "format": "json"})
    focus_says("fish 1a")

    key("ctrl+comma")
    enter_text(f"{base}/other/")
    shown(f"Now searching with {base}/other")
    key("Return")
    saved = json.loads(settings.read_text())
    assert (saved["instance"], saved["instances"]) == (f"{base}/other", [base, f"{base}/other"]), saved
    key("alt+s")
    enter_text("dogs")
    wait("the new instance is used", lambda: last_search()[0] == "/other/search")
    focus_says("dogs 1a")

    key("ctrl+comma")
    enter_text("two words")
    shown("That is not a web address")
    key("Return", "ctrl+comma")
    enter_text(f"{base}/closed")
    shown(f"Now searching with {base}/closed")
    key("Return", "alt+s")
    enter_text("birds")
    shown("does not let apps search")
    key("Return")

    key("ctrl+q")
    wait("Ctrl+Q closes the window", lambda: app.poll() == 0)

    settings.write_text(json.dumps({"instance": base, "instances": [base]}))
    app = subprocess.Popen([sys.argv[1], "two words"])
    focus_says("two words 1a")
    key("ctrl+q")
    wait("it closes after a search from the command line", lambda: app.poll() == 0)
    print("PASSED")
finally:
    app.kill()
    manager.kill()
