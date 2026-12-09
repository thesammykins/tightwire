import Foundation

/// What the Mac app is doing, for other local programs such as a Stream Deck
/// plugin: `~/Library/Application Support/Tightwire/status.json`.
///
/// Written atomically, and only when the state, line or peer changes. On a
/// clean quit the state is "stopped"; after a crash the file keeps the last
/// state, so readers also check that `pid` is still alive.
public struct TightwireStatus: Codable, Equatable, Sendable {
    public enum State: String, Codable, Sendable {
        case unpaired, idle, searching, streaming, warning, error, code, stopped
    }

    public var version = 1
    public var state: State
    /// The menu's one-line status, for display.
    public var line: String
    public var peer: String
    public var pid: Int32
    public var updatedAt: Date

    public init(state: State, line: String, peer: String, pid: Int32 = getpid(), updatedAt: Date = Date()) {
        self.state = state
        self.line = line
        self.peer = peer
        self.pid = pid
        self.updatedAt = updatedAt
    }
}

public final class StatusFile {
    public static let defaultURL = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent("Library/Application Support/Tightwire/status.json")

    public let url: URL
    private var last: TightwireStatus?
    private let encoder: JSONEncoder = {
        let e = JSONEncoder()
        e.dateEncodingStrategy = .iso8601
        e.outputFormatting = [.sortedKeys]
        return e
    }()

    public init(url: URL = StatusFile.defaultURL) {
        self.url = url
    }

    /// Writes `status` unless it says the same as the last one published.
    /// A failed write is logged once and retried at the next change.
    public func publish(_ status: TightwireStatus) {
        if let last, last.state == status.state, last.line == status.line, last.peer == status.peer { return }
        last = status
        do {
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try encoder.encode(status).write(to: url, options: .atomic)
        } catch {
            AppLog.shared.write("status", "could not write \(url.path): \(error)")
        }
    }
}
