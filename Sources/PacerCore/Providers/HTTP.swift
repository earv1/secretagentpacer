import Foundation

public protocol HTTPTransport: Sendable {
    func send(_ req: URLRequest) async throws -> (Data, Int)
}

public enum HTTP {
    public static let session: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.timeoutIntervalForRequest = 20
        c.timeoutIntervalForResource = 30
        c.httpCookieStorage = nil
        c.urlCache = nil
        return URLSession(configuration: c)
    }()

    public static let userAgent = "SecretAgentPacer/1.0"

    public static func send(_ req: URLRequest) async throws -> (Data, Int) {
        var r = req
        if r.value(forHTTPHeaderField: "User-Agent") == nil {
            r.setValue(userAgent, forHTTPHeaderField: "User-Agent")
        }
        if r.value(forHTTPHeaderField: "Accept") == nil {
            r.setValue("application/json", forHTTPHeaderField: "Accept")
        }
        do {
            let (d, resp) = try await session.data(for: r)
            return (d, (resp as? HTTPURLResponse)?.statusCode ?? 0)
        } catch {
            throw ProviderError("Network error: \(error.localizedDescription)")
        }
    }

    /// Short, token-free error text from a JSON error body (max 160 chars).
    public static func errorSummary(_ data: Data) -> String {
        if let o = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
            if let e = o["error"] as? [String: Any], let m = e["message"] as? String { return String(m.prefix(160)) }
            if let m = o["message"] as? String { return String(m.prefix(160)) }
            if let d = o["detail"] as? String { return String(d.prefix(160)) }
        }
        return ""
    }
}

public struct DefaultHTTPTransport: HTTPTransport {
    public init() {}
    public func send(_ req: URLRequest) async throws -> (Data, Int) {
        try await HTTP.send(req)
    }
}
