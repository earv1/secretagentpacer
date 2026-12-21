import Foundation

public enum J {
    public static func object(_ data: Data, _ what: String) throws -> [String: Any] {
        guard let o = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw ProviderError("\(what): response is not a JSON object")
        }
        return o
    }

    public static func any(_ data: Data, _ what: String) throws -> Any {
        do {
            return try JSONSerialization.jsonObject(with: data)
        } catch {
            throw ProviderError("\(what): invalid JSON (\(error.localizedDescription))")
        }
    }

    public static func dict(_ v: Any?) -> [String: Any]? { v as? [String: Any] }
    public static func array(_ v: Any?) -> [Any]? { v as? [Any] }
    public static func string(_ v: Any?) -> String? { (v as? String).flatMap { $0.isEmpty ? nil : $0 } }

    public static func double(_ v: Any?) -> Double? {
        guard let v else { return nil }
        // Check exact Swift Bool first so NSNumber(0)/NSNumber(1) don't bridge to Bool on Darwin.
        if type(of: v) == Bool.self { return nil }
        if let n = v as? NSNumber {
            // Avoid treating JSON booleans bridged as CFBoolean/NSNumber as 0/1.
            if CFGetTypeID(n) == CFBooleanGetTypeID() { return nil }
            return n.doubleValue
        }
        if let s = v as? String { return Double(s) }
        return nil
    }

    public static func bool(_ v: Any?) -> Bool? { (v as? NSNumber)?.boolValue }
}

public enum DateParsing {
    private static let frac: ISO8601DateFormatter = {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return f
    }()

    private static let plain: ISO8601DateFormatter = {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime]
        return f
    }()

    public static func iso8601(_ s: String?) -> Date? {
        guard let s, !s.isEmpty else { return nil }
        return frac.date(from: s) ?? plain.date(from: s)
    }

    /// Number -> epoch; values > 1e12 are milliseconds. Strings are tried as ISO8601 first.
    public static func epochOrISO(_ v: Any?) -> Date? {
        if let s = v as? String { return iso8601(s) ?? Double(s).map(fromEpoch) }
        if let d = J.double(v) { return fromEpoch(d) }
        return nil
    }

    public static func fromEpoch(_ d: Double) -> Date {
        Date(timeIntervalSince1970: d > 1e12 ? d / 1000 : d)
    }
}

/// Lightweight declarative JSON path extractor supporting:
/// - Optional leading `$.`
/// - Dot-separated object keys: `data.usage.percent`
/// - Quoted keys with dots/spaces: `["rate.limit"].used`
/// - Positive and negative array indices: `items[0].value`, `values[1][-1]`
public enum JSONPathExtractor {
    private enum Token {
        case key(String)
        case index(Int)
    }

    public static func extract(_ path: String, from root: Any) -> Any? {
        let trimmed = path.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        guard let tokens = tokenize(trimmed) else { return nil }

        var current: Any = root
        for token in tokens {
            switch token {
            case .key(let key):
                guard let dict = current as? [String: Any], let next = dict[key], !(next is NSNull) else {
                    return nil
                }
                current = next
            case .index(let idx):
                guard let arr = current as? [Any], !arr.isEmpty else { return nil }
                let resolved = idx < 0 ? arr.count + idx : idx
                guard resolved >= 0 && resolved < arr.count else { return nil }
                let next = arr[resolved]
                if next is NSNull { return nil }
                current = next
            }
        }
        return current
    }

    private static func tokenize(_ raw: String) -> [Token]? {
        var s = raw
        if s == "$" { return [] }
        if s.hasPrefix("$.") {
            s.removeFirst(2)
        } else if s.hasPrefix("$") {
            s.removeFirst(1)
        }

        var tokens: [Token] = []
        var i = s.startIndex

        while i < s.endIndex {
            let ch = s[i]
            if ch == "." {
                i = s.index(after: i)
                continue
            }
            if ch == "[" {
                i = s.index(after: i)
                guard i < s.endIndex else { return nil }
                if s[i] == "\"" || s[i] == "'" {
                    let quote = s[i]
                    i = s.index(after: i)
                    var key = ""
                    while i < s.endIndex && s[i] != quote {
                        if s[i] == "\\" {
                            let next = s.index(after: i)
                            if next < s.endIndex {
                                key.append(s[next])
                                i = s.index(after: next)
                                continue
                            }
                        }
                        key.append(s[i])
                        i = s.index(after: i)
                    }
                    guard i < s.endIndex, s[i] == quote else { return nil }
                    i = s.index(after: i)
                    guard i < s.endIndex, s[i] == "]" else { return nil }
                    i = s.index(after: i)
                    tokens.append(.key(key))
                } else {
                    let start = i
                    while i < s.endIndex && s[i] != "]" {
                        i = s.index(after: i)
                    }
                    guard i < s.endIndex, s[i] == "]" else { return nil }
                    let numStr = String(s[start..<i]).trimmingCharacters(in: .whitespaces)
                    guard let idx = Int(numStr) else { return nil }
                    i = s.index(after: i)
                    tokens.append(.index(idx))
                }
            } else {
                let start = i
                while i < s.endIndex && s[i] != "." && s[i] != "[" {
                    i = s.index(after: i)
                }
                let key = String(s[start..<i])
                if !key.isEmpty {
                    tokens.append(.key(key))
                }
            }
        }
        return tokens
    }
}
