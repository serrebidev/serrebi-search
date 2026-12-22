# Search

Search is a web search app for Linux that works well with a screen reader. You type, press Enter, and arrow through a plain list of results. No web page to find your way around, no ads. It's part of [SerrebiOS](https://github.com/serrebidev/SerrebiOS).

It gets its results from [SearXNG](https://docs.searxng.org/), which asks Google, DuckDuckGo, Brave and many others for you. I run a public one at [search.serrebiradio.com](https://search.serrebiradio.com), and that's what the app uses until you pick another.

## Install

On SerrebiOS, open App Store, choose Browse, then Serrebi apps, and install Search. Or in a terminal:

```sh
sudo dnf5 install serrebi-web-search
```

On another Linux with GTK 3, download `serrebi-search-linux-x86_64.tar.gz` from [the latest release](https://github.com/serrebidev/serrebi-search/releases/latest), unpack it and run `serrebi-search`. It's built on Debian 13 and tested on Fedora 45.

## Use it

Type what you're looking for and press **Enter**. When the results are in, you land on the first one. Each result reads its name, then its description, then its URL, then the search engines that found it.

- **Enter** opens the result in your default browser.
- **Shift+F10** or the **Applications key** opens the context menu: Open, Copy URL, and Open in browser, which lists every browser you have.
- **Alt+S** goes to the search field.
- **Alt+T** goes to the search type: General, Images, Videos, News, Map, Music, IT, Science, Files, Social media, and any others the instance has. Pick one, then press **Alt+E** to search again.
- **Alt+R** goes to the results.
- **Alt+M** loads more results and takes you to the first new one.
- **Ctrl+Comma** opens Settings, for the search engines and the SearXNG instance.
- **Ctrl+Q** quits.

From a terminal or a script, `serrebi-web-search words to find` opens the window with the results. On other Linux systems the command is `serrebi-search`. In SerrebiOS, the Windows key search does this for you: when no app matches, press Enter to search the web.

## Choose the engines

Press **Ctrl+Comma**, then **Alt+E** for the list of engines. Each one says which search types it's for. **Space** turns it on or off. Tab to **OK** and press **Enter** to save. Your choices are kept separately for each instance.

On search.serrebiradio.com, Google's results come first, then Brave's, then DuckDuckGo's, then the rest.

## Use your own instance

Press **Ctrl+Comma**, type the address and press **Enter**. The app checks that it answers before it switches, and remembers every instance you've used.

The instance has to allow the JSON format. Many public ones have it off, and the app tells you when that's the case. On your own instance, add `json` to `search: formats:` in `settings.yml`.

## Limits on search.serrebiradio.com

It's free for everyone, so I ask for some common sense. Refreshing a pile of tabs is fine. An address that makes 150 searches in 5 minutes, or 600 in an hour, is blocked from serrebiradio.com for an hour, and longer each time it happens again. The server's log of searches holds the time and the address, never what you searched for. When an engine fails, SearXNG's error log can hold the words of that search, without the address.

## Build it

You need Rust, CMake, Ninja, Clang and the GTK 3 development files.

```sh
cargo build --release
cargo test
```

`tools/ui-test.py` runs the window by keyboard and checks what a screen reader gets. Its first lines say how to start it.

## License

[MIT](LICENSE)
