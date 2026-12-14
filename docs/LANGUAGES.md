# Languages

The interface comes in English, Ukrainian, Simplified Chinese, Polish and Russian. **Settings → Language** picks one, or follows the languages of your system. In `settings.json` it is the `language` key: `"system"`, or a code such as `"pl"`, `"ru"`, `"uk"`, `"zh-CN"`.

What pi, the model and plugins write is not translated: answers, tool output, pi's own error messages, the titles a plugin gives its buttons. Right-to-left languages are not supported, because the layout does not mirror.

## Add a language, or change a text

Every text is a line in a [Fluent](https://projectfluent.org/fluent/guide/) file, one file per language:

```ftl
hub-new-session = New session
hub-close-question = Close "{ $title }"?
changes-files = { $count ->
    [one] { $count } file
   *[other] { $count } files
}
```

Your own files live in the `languages` folder next to `settings.json`. The app reads them again whenever one is saved, so you see an edit at once.

- **A new language.** Press "New language" in Settings. It writes `my-language.ftl` with all the English texts, selects it and opens it in your editor. Translate what comes after each `=`. Then name the file after the language's code (`de.ftl`, `pt-BR.ftl`) and pick it in Settings again: the code decides how numbers choose a plural form.
- **Other words for a built-in language.** A file named after it (`ru.ftl`) only needs the lines you want to change. The rest stays as shipped.

A text that a file does not have is shown in English. A mistake in a file is listed in Settings under the language row, and the lines that parse still work.

Rules of the format that matter here:

- Keep the id on the left and every `{ $name }` as they are. The app fills the names in.
- A number picks a form with `{ $count -> … }`. The forms a language has are its [CLDR plural categories](https://www.unicode.org/cldr/charts/latest/supplemental/language_plural_rules.html): `one` and `other` in English, `one`, `few` and `many` in Polish, Russian and Ukrainian, only `other` in Chinese. One form is marked with `*` as the default.
- Write shortcuts the macOS way, `⌘⇧R`. On Linux and Windows the app shows `Ctrl+Shift+R`.

## Send a translation

A language you want everyone to have goes into `assets/languages/<code>.ftl`, with one line added to `BUILT_IN` in `src/i18n.rs`. `cargo test` checks that a shipped language has every text of `en.ftl`, has none of its own, uses only the `{ $names }` English has, and that every text formats without an error.

Fixes to an existing translation are welcome too: open a pull request that changes the line.

## For code

A text the user sees is never a string in the code. It goes through the `t!` macro:

```rust
Label::new(t!("hub-new-session"))
t!("hub-close-question", title = title)
t!("changes-files", count = files.len())   // a number picks the plural form
```

Add the text to `assets/languages/en.ftl` and to every other file in that folder; the tests fail until all of them have it. Don't build a sentence out of translated pieces: word order differs between languages, so one sentence is one message.

Left in English on purpose: errors a plugin gets back from the app (`src/chat/remote.rs`, plugin manifest errors), log lines on stderr, and anything pi sends.
