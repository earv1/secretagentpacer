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
        return URLSession(configuration: c, delegate: RedirectCredentialStripper(), delegateQueue: nil)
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

/// Drops credential-bearing headers when a redirect crosses to a different host, so tokens
/// sent to the configured endpoint are never forwarded to a third party.
public final class RedirectCredentialStripper: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
    private static let sensitiveHeaderFragments = ["authorization", "auth", "token", "secret", "key", "cookie"]

    public func urlSession(_ session: URLSession,
                           task: URLSessionTask,
                           willPerformHTTPRedirection response: HTTPURLResponse,
                           newRequest request: URLRequest,
                           completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(Self.sanitizedRedirect(request, from: response.url))
    }

    /// Returns `request` without credential headers when its host differs from `origin`'s host.
    public static func sanitizedRedirect(_ request: URLRequest, from origin: URL?) -> URLRequest {
        guard let newHost = request.url?.host?.lowercased(),
              let oldHost = origin?.host?.lowercased(),
              newHost != oldHost else {
            return request
        }
        var sanitized = request
        for name in (request.allHTTPHeaderFields ?? [:]).keys {
            let lower = name.lowercased()
            if sensitiveHeaderFragments.contains(where: { lower.contains($0) }) {
                sanitized.setValue(nil, forHTTPHeaderField: name)
            }
        }
        return sanitized
    }
}
