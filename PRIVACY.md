# Look Privacy Policy

Look searches your apps and files locally and does not send usage telemetry. **Web answers and search suggestions are on by default.** These features can send text to online services while you type, before you press Enter.

To turn off both features, disable AI in Settings or set `ai_enabled = false` in `~/.look/config`. You can still search locally. If you explicitly start a web search with Cmd+Enter or Ctrl+Enter, your chosen search engine receives the query.

## What Look keeps on your device

- **Search and ranking.** Look stores an index of apps and files, including names and paths, and uses local history to rank results.
- **Clipboard history.** Look saves recent copied text across restarts. The default limit is 10 entries. Set `clipboard_history_limit` to a value from 10 to 100. Copied text can include sensitive information if the source app does not mark it as secret.
- **Settings and personal data.** Look stores preferences, tasks and remembered facts locally. On macOS, features such as meeting shortcuts and contact lookup use the calendar or contacts you grant Look access to. You can revoke access in System Settings under Privacy & Security.

On Windows and Linux, Look stores clipboard history in `look/clipboard.json` under your user data directory. Set `clipboard_history_enabled = false` to stop recording and delete saved clips on these platforms. On macOS, clips share the `look.db` database with other Look data. Deleting that database also removes other records.

## When information leaves your device

| Feature | What the service receives |
| --- | --- |
| Web answers and suggestions | Search and reference services such as DuckDuckGo and Wikipedia may receive your query or terms from it. |
| AI providers | The provider you select receives your prompt. A remote server or cloud model processes it off-device. Look only attaches calendar data, clipboard content or remembered facts to remote requests if you allow remote context in Settings. Text you include in the prompt itself goes to the provider. |
| Translation | Online translation services receive the text to translate and language choices. |
| Weather and live prices | Weather services may receive a place name or coordinates. An IP lookup can estimate your location. Currency and cryptocurrency services receive requests for rate or price data. |
| Updates and speed tests | Update checks contact GitHub for release information. Speed tests exchange test data with measurement servers. |

The on-device model on macOS processes prompts locally. Web lookups can still run separately. Turning off web answers and suggestions does not disable other network features.

Online services can see your IP address and the time of each request. Their own privacy policies govern how they use and retain that information. Deleting local history does not delete data already sent to a provider.

## Questions and reports

See the [feature guide](docs/features.md) for platform-specific settings. For general questions, [open an issue](https://github.com/kunkka19xx/look/issues) without including personal data. To report a potential data leak, follow the [private reporting instructions](SECURITY.md).
