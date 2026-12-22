# Changelog

## 0.1.4

- The first results come sooner. Only the engine behind the top results, and engines that kept up with it in all of their last searches, are waited for. The others are still asked, and their results go to the end of the list.

## 0.1.3

Searching is faster, and every engine is still asked.

- Results show as soon as the quick engines answer. Those of slower engines are added to the end of the list, and your place in the list does not move. Search learns which engines are slow from your first search of each type. The engine behind the top results is never put last.
- The next page is loaded when you come near the end of the list, so More results answers right away.
- The connection to the instance stays open between searches, and opens while you type.
- The types and engines are remembered, so they are there as soon as Search starts.

## 0.1.2

- Starting Search with words on the command line reads the first result every time, not only the name of the list.

## 0.1.1

- Results whose address names no website, such as `http:///go/v1/...`, are no longer listed. They could not be opened.

## 0.1.0

- First release. Search the web through [search.serrebiradio.com](https://search.serrebiradio.com) or your own SearXNG instance.
- Each result reads its name, then its description, then its URL, then the engines that found it. Enter opens it in your default browser.
- The context menu copies the URL, or opens the result in any browser you have installed.
- Turn search engines on and off in Settings.
- Switch between every search type the instance has, such as images, news, music and files.
