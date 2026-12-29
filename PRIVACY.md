# Look Privacy Policy

Look searches your apps and files locally and does not send usage telemetry. **Web answers and search suggestions are on by default.** These features can send text to online services while you type, before you press Enter.

AI chat and on-device AI are available only on macOS. Web answers and suggestions work on all three platforms. To turn off both web features:

- **macOS:** Turn off **Enable AI & web answers** in Settings.
- **Linux and Windows:** In **Settings → Advanced → Web**, turn off inline answers and web search suggestions and save your changes. Reloading the config file alone can leave these features active.

You can still search locally. If you explicitly start a web search with Cmd+Enter or Ctrl+Enter, your chosen search engine receives the query.

## What Look keeps on your device

- **Search and ranking.** Look stores an index of apps and files, including names and paths, and uses local history to rank results.
- **Settings and personal data.** Look stores preferences, tasks and remembered facts locally. On macOS, features such as meeting shortcuts and contact lookup use the calendar or contacts you grant Look access to. You can revoke access in System Settings under Privacy & Security.

### Clipboard history

Look saves copied text and images across restarts. Even sensitive text can be recorded if the source app does not mark it as secret. The text list shows 10 entries by default (`clipboard_history_limit`, 10–100). The image list defaults to 20 (`clipboard_image_limit`, 5–50).

- **macOS:** These settings limit what you see. The shared `look.db` database can retain up to 5,000 text entries and 50 image records. Older clips may still be on disk after they disappear from the list. Look stores images and thumbnails separately in `clipboard-images`. Deleting the database alone can leave those files behind and removes unrelated Look data.
- **Linux and Windows:** The limits also control how many entries Look keeps. Under the Look user data directory, `clipboard.json` holds text, `clipboard-images.json` lists images, and `clipboard-images` holds images and thumbnails. Turning off clipboard history (`clipboard_history_enabled = false`) stops recording and clears both histories when the setting takes effect.

To remove a saved image, select it in Look’s clipboard image history and use the delete action. This removes the record and its associated image files.

## When information leaves your device

| Feature | What the service receives |
| --- | --- |
| Web answers and suggestions | Search and reference services such as DuckDuckGo and Wikipedia may receive your query or terms from it. |
| AI providers (macOS only) | The provider you select receives your prompt. A remote server or cloud model processes it off-device. |
| Translation | Online translation services receive the text to translate and language choices. |
| Weather and live prices | Weather services may receive a place name or coordinates. An IP lookup can estimate your location. Currency and cryptocurrency services receive requests for rate or price data. |
| Updates and speed tests | Update checks contact GitHub for release information. Speed tests exchange test data with measurement servers. |

**Continuing a chat on macOS:** The remote context setting controls whether Look adds information such as calendar entries, clipboard text and remembered facts to a remote request. It does not filter the conversation history. For example, a local translation can put copied text in the conversation. If you switch to a remote provider and continue that chat, Look may send that text with recent messages **even when remote context is off**. Start a new chat before switching providers to avoid sharing the earlier conversation.

The on-device model on macOS processes prompts locally. Web lookups can still run separately. Turning off web answers and suggestions does not disable other network features.

Online services can see your IP address and the time of each request. Their own privacy policies govern how they use and retain that information. Deleting local history does not delete data already sent to a provider.

## Questions and reports

See the [feature guide](docs/features.md) for platform-specific settings. For general questions, [open an issue](https://github.com/kunkka19xx/look/issues) without including personal data. To report a potential data leak, follow the [private reporting instructions](SECURITY.md).
