import Combine
import Foundation
import OSLog

/// What the browser lists and filters by, whatever it installs.
nonisolated protocol LookbookListing: Identifiable {
    var id: String { get }
    var name: String { get }
    var description: String { get }
    var readme: String { get }
}

/// The lookbook catalog: ready-made sources you can install without leaving
/// Look, the way Obsidian lists community plugins.
///
/// Fetching lives here rather than in the engine because `URLSession` is where
/// every other network call in this app already happens, and the engine
/// gaining an HTTP client would make "local search and indexing never make
/// network calls" a footnote instead of a fact. Nothing here runs until
/// somebody opens the browse section: it is an explicit action, like
/// translation or the update check, not something that happens on launch.
@MainActor
final class LookbookCatalog: ObservableObject {
    static let shared = LookbookCatalog()

    /// One ready-made source, as the catalog describes it. Mirrors an entry in
    /// lookbook's `index.json`, which `make index` generates there.
    struct Entry: Decodable, LookbookListing, Equatable {
        let id: String
        let name: String
        let description: String
        /// Where it works *as written*. An entry is listed on other platforms
        /// but cannot be installed there.
        let platforms: [String]
        /// Programs it cannot work without, usually because a helper script
        /// runs them and no block ever names them.
        let requires: [String]
        /// Declarations, copied into `~/.look/sources`.
        let files: [String]
        /// Helper scripts, copied into `~/.look/bin` and made executable.
        let bin: [String]
        let readme: String
        /// Where its files sit, relative to the catalog's base.
        let path: String
    }

    struct Theme: Decodable, LookbookListing {
        static let file = "theme.toml"

        let id: String
        let name: String
        let description: String
        /// Images its file names, relative to `path`.
        let images: [String]
        let readme: String
        let path: String
        /// Changes with the theme's files, which is how an update shows.
        let hash: String
    }

    private struct Index: Decodable {
        let base: String
        /// The same files as pages a person can read. Kept apart from `base`,
        /// which serves raw bytes: right for a `.toml` about to be parsed,
        /// wrong for a README somebody clicked to read.
        let web: String?
        let sources: [Entry]
        /// Missing from a catalog older than themes.
        let themes: [Theme]?
    }

    enum Reading: Equatable {
        case idle
        case loading
        case ready([Entry])
        case failed(String)
    }

    @Published private(set) var reading: Reading = .idle
    @Published private(set) var themes: [Theme] = []
    /// Programs from every entry's `requires` that this machine lacks, asked
    /// once per catalog rather than per card: the answer cannot change while
    /// the list is on screen, and a card redrawing per keystroke must not go
    /// back to disk for it.
    @Published private(set) var missing: Set<String> = []

    private var base = ""
    private var web = ""
    /// Counts probes. Each visit starts one and nothing orders them, so an
    /// older answer finishing late could put back a state the machine has
    /// already left. Only the newest may write `missing`.
    private var probeGeneration = 0
    private let session: URLSession
    private let log = Logger(subsystem: "noah-code.Look", category: "LookbookCatalog")

    private static let indexURL = URL(
        string: "https://raw.githubusercontent.com/kunkka19xx/lookbook/main/index.json"
    )!

    /// Points the browser at a checkout instead of GitHub, which is how this
    /// is worked on before a change to lookbook is merged. A path or a URL.
    private static let overrideKey = "LOOK_LOOKBOOK_INDEX"

    private static let requestTimeout: TimeInterval = 15
    /// GitHub sends `max-age=300`, so the shared URL cache would answer a
    /// visit right after a merge with the list from before it.
    private static let cachePolicy: URLRequest.CachePolicy = .reloadIgnoringLocalCacheData

    init(session: URLSession = .shared) {
        self.session = session
    }

    static var thisPlatform: String { "macos" }

    /// Reads the catalog again on every visit, as Linux does. A copy kept for
    /// the process hides whatever was merged to lookbook since, and the list
    /// would read as "that source was never published". It is a few KB.
    func load() {
        if case .loading = reading { return }
        reading = .loading
        Task { await fetch() }
    }

    private func fetch() async {
        let url = Self.resolvedURL()
        do {
            let data: Data
            if url.isFileURL {
                data = try Data(contentsOf: url)
            } else {
                let (body, response) = try await session.data(for: Self.request(url))
                guard let http = response as? HTTPURLResponse, http.statusCode == 200 else {
                    reading = .failed("Could not reach lookbook.")
                    return
                }
                data = body
            }

            let index = try JSONDecoder().decode(Index.self, from: data)
            base = index.base
            // Declared, never derived from `base`: see "What Look reads
            // from index.json" in lookbook's CONTRIBUTING. Empty only for a
            // catalog predating the field.
            web = index.web ?? ""
            themes = index.themes ?? []
            reading = .ready(index.sources)
            await probeRequirements(of: index.sources)
        } catch {
            log.debug("lookbook catalog: \(error.localizedDescription, privacy: .public)")
            reading = .failed("Could not read the lookbook catalog.")
        }
    }

    /// One pass over every program any entry asks for, off the main thread
    /// because each name is a walk along `PATH`.
    private func probeRequirements(of entries: [Entry]) async {
        probeGeneration += 1
        let generation = probeGeneration

        let wanted = Array(Set(entries.flatMap(\.requires))).sorted()
        guard !wanted.isEmpty else {
            missing = []
            return
        }
        let absent = await Task.detached {
            EngineBridge.shared.lookbookMissing(programs: wanted)
        }.value
        guard generation == probeGeneration else { return }
        missing = Set(absent)
    }

    /// An entry's files, fetched in the order they will be written. Returns
    /// nil rather than a partial install: a declaration whose helper script
    /// failed to download is a row that does nothing.
    func fetchFiles(for entry: Entry) async -> LookbookInstall? {
        do {
            var declarations: [LookbookInstall.NamedFile] = []
            for name in entry.files {
                declarations.append(.init(name: name, contents: try await text(entry.path + name)))
            }
            var scripts: [LookbookInstall.NamedFile] = []
            for name in entry.bin {
                scripts.append(.init(name: name, contents: try await text(entry.path + "bin/\(name)")))
            }
            return LookbookInstall(declarations: declarations, scripts: scripts)
        } catch {
            log.debug("lookbook fetch: \(error.localizedDescription, privacy: .public)")
            return nil
        }
    }

    /// Downloads a theme and installs it. Returns why it could not, or nil.
    func install(_ theme: Theme) async -> String? {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: folder) }
        do {
            for name in [Theme.file] + theme.images {
                // The names are remote text, so none may climb out of the folder.
                guard !name.components(separatedBy: "/").contains("..") else { throw URLError(.badURL) }
                let file = folder.appendingPathComponent(name)
                let contents = try await data(theme.path + name)
                try FileManager.default.createDirectory(
                    at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
                try contents.write(to: file)
            }
        } catch {
            log.debug("lookbook theme: \(error.localizedDescription, privacy: .public)")
            return "Could not read \(theme.id) from lookbook."
        }
        let installed = await Task.detached(priority: .userInitiated) {
            EngineBridge.shared.installTheme(from: folder, id: theme.id, hash: theme.hash)
        }.value
        guard let installed else { return "Could not install \(theme.id)." }
        return installed.problem
    }

    private func text(_ path: String) async throws -> String {
        guard let text = String(data: try await data(path), encoding: .utf8) else {
            throw URLError(.cannotDecodeContentData)
        }
        return text
    }

    private func data(_ path: String) async throws -> Data {
        guard let url = Self.resolve(base: base, path) else {
            throw URLError(.badURL)
        }
        if url.isFileURL {
            return try Data(contentsOf: url)
        }
        let (body, response) = try await session.data(for: Self.request(url))
        guard let http = response as? HTTPURLResponse, http.statusCode == 200 else {
            throw URLError(.badServerResponse)
        }
        return body
    }

    /// Files are read past the cache too, so an install fetches the same
    /// revision the freshly read list describes.
    private static func request(_ url: URL) -> URLRequest {
        URLRequest(url: url, cachePolicy: cachePolicy, timeoutInterval: requestTimeout)
    }

    /// Where an entry's README can be read: the rendered page on GitHub, in a
    /// browser.
    ///
    /// Always the web page, even when the catalog is coming from a checkout.
    /// A local `.md` opens in whatever handles the extension, which is an
    /// editor showing the raw text, and the formatting is the reason someone
    /// clicked.
    func readme(for entry: some LookbookListing) -> URL? {
        guard !web.isEmpty, !entry.readme.isEmpty else { return nil }
        return URL(string: web + entry.readme)
    }

    /// The directory the override points into, or nil when the catalog is
    /// coming over the network.
    private static func localRoot() -> URL? {
        guard let override = ProcessInfo.processInfo.environment[overrideKey],
            !override.isEmpty,
            URL(string: override)?.scheme == nil
        else {
            return nil
        }
        return URL(fileURLWithPath: override).deletingLastPathComponent()
    }

    private static func resolvedURL() -> URL {
        guard let override = ProcessInfo.processInfo.environment[overrideKey],
            !override.isEmpty
        else {
            return indexURL
        }
        return URL(string: override).flatMap { $0.scheme == nil ? nil : $0 }
            ?? URL(fileURLWithPath: override)
    }

    /// A relative path against the catalog's base, which is a checkout
    /// directory under the override and a raw.githubusercontent URL otherwise.
    ///
    /// Nil when the entry names something that is not a URL. It used to fall
    /// back to the index, which meant fetching `index.json` and installing it
    /// as somebody's declaration.
    private static func resolve(base: String, _ relative: String) -> URL? {
        if let local = localRoot() {
            return local.appendingPathComponent(relative)
        }
        return URL(string: base + relative)
    }
}
