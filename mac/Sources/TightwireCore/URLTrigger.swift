import Foundation

/// tightwire://deck/pc | mac | toggle and tightwire://stream/start | stop |
/// toggle (Stream Deck "Open URL" buttons). Any app or web page can open a
/// URL, so they act only once the owner has allowed them; the first one asks
/// (SPEC §9, security).
public enum URLTrigger {
    public enum StreamAction: String, Equatable, Sendable { case start, stop, toggle }

    public enum Request: Equatable, Sendable {
        case deck(Wire.DeckTarget)
        case stream(StreamAction)
    }

    public enum Decision: Equatable { case act(Request), ask(Request), ignore(String) }

    public static func request(of url: URL) -> Request? {
        guard url.scheme == "tightwire" else { return nil }
        let action = url.lastPathComponent.lowercased()
        switch url.host {
        case "deck":
            switch action {
            case "pc": return .deck(.pc)
            case "mac": return .deck(.mac)
            case "toggle": return .deck(.toggle)
            default: return nil
            }
        case "stream":
            return StreamAction(rawValue: action).map(Request.stream)
        default:
            return nil
        }
    }

    public static func decide(_ url: URL, allowed: Bool, alreadyAsked: Bool) -> Decision {
        guard let r = request(of: url) else { return .ignore("unknown URL \(url.absoluteString)") }
        if allowed { return .act(r) }
        return alreadyAsked ? .ignore("URL triggers are off (Stream Deck pane)") : .ask(r)
    }
}
