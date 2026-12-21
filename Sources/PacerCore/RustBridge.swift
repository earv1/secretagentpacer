import CPacerFFI
import Foundation

public struct RustFFIError: Error, LocalizedError, Sendable {
    public let kind: String
    public let message: String

    public init(kind: String, message: String) {
        self.kind = kind
        self.message = message
    }

    public var errorDescription: String? { message }
}

private struct RustEnvelope<T: Decodable>: Decodable {
    let ok: T?
    let err: RustErrorPayload?
}

private struct RustErrorPayload: Decodable {
    let kind: String
    let message: String
}

private struct EmptyRequest: Encodable {}

enum RustBridge {
    private static let isoWithFractional: ISO8601DateFormatter = {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return f
    }()

    private static let isoStandard: ISO8601DateFormatter = {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime]
        return f
    }()

    static func makeEncoder() -> JSONEncoder {
        let enc = JSONEncoder()
        enc.dateEncodingStrategy = .custom { date, encoder in
            var container = encoder.singleValueContainer()
            try container.encode(isoWithFractional.string(from: date))
        }
        return enc
    }

    static func makeDecoder() -> JSONDecoder {
        let dec = JSONDecoder()
        dec.dateDecodingStrategy = .custom { decoder in
            let container = try decoder.singleValueContainer()
            let str = try container.decode(String.self)
            if let d = isoWithFractional.date(from: str) ?? isoStandard.date(from: str) {
                return d
            }
            throw DecodingError.dataCorruptedError(in: container, debugDescription: "Invalid ISO8601 date: \(str)")
        }
        return dec
    }

    static func decodeEnvelope<Res: Decodable>(_ ptr: UnsafeMutablePointer<CChar>?) throws -> Res {
        guard let ptr else {
            throw RustFFIError(kind: "null_response", message: "FFI returned null pointer")
        }
        defer { pacer_string_free(ptr) }
        let jsonStr = String(cString: ptr)
        let data = Data(jsonStr.utf8)
        let env = try makeDecoder().decode(RustEnvelope<Res>.self, from: data)
        if let err = env.err {
            throw RustFFIError(kind: err.kind, message: err.message)
        }
        guard let ok = env.ok else {
            throw RustFFIError(kind: "empty_response", message: "FFI envelope missing 'ok' and 'err'")
        }
        return ok
    }

    static func callJSON<Req: Encodable, Res: Decodable>(
        _ fn: (UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>?,
        req: Req
    ) throws -> Res {
        let data = try makeEncoder().encode(req)
        guard let reqStr = String(data: data, encoding: .utf8) else {
            throw RustFFIError(kind: "encode", message: "Failed to encode request as UTF-8")
        }
        return try reqStr.withCString { cStr in
            try decodeEnvelope(fn(cStr))
        }
    }

    static func callVoidJSON<Res: Decodable>(
        _ fn: () -> UnsafeMutablePointer<CChar>?
    ) throws -> Res {
        try decodeEnvelope(fn())
    }

    static func callHandleJSON<Req: Encodable, Res: Decodable>(
        _ handle: OpaquePointer,
        _ fn: (OpaquePointer?, UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>?,
        req: Req
    ) throws -> Res {
        let data = try makeEncoder().encode(req)
        guard let reqStr = String(data: data, encoding: .utf8) else {
            throw RustFFIError(kind: "encode", message: "Failed to encode request as UTF-8")
        }
        return try reqStr.withCString { cStr in
            try decodeEnvelope(fn(handle, cStr))
        }
    }

    static func callHandleVoidJSON<Res: Decodable>(
        _ handle: OpaquePointer,
        _ fn: (OpaquePointer?, UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>?
    ) throws -> Res {
        try callHandleJSON(handle, fn, req: EmptyRequest())
    }

    static func mapProviderError(_ error: Error) -> ProviderError {
        if let pe = error as? ProviderError { return pe }
        if let re = error as? RustFFIError { return ProviderError(re.message) }
        return ProviderError(error.localizedDescription)
    }

    static func mapConfigError(_ error: Error) -> ConfigError {
        if let ce = error as? ConfigError { return ce }
        if let re = error as? RustFFIError {
            switch re.kind {
            case "invalidJSON": return .invalidJSON(re.message)
            case "secretNotAllowed": return .secretNotAllowed(path: re.message)
            case "ioError": return .ioError(re.message)
            case "unsupportedVersion":
                let digits = re.message.components(separatedBy: CharacterSet.decimalDigits.inverted).joined()
                return .unsupportedVersion(Int(digits) ?? 0)
            case "validationFailed":
                return .validationFailed(re.message.components(separatedBy: "; "))
            default:
                return .invalidJSON(re.message)
            }
        }
        return .invalidJSON(error.localizedDescription)
    }
}

private struct ScriptCallbackEnvelope: Encodable {
    let okBase64: String?
    let err: ScriptCallbackErr?
}

private struct ScriptCallbackErr: Encodable {
    let kind: String
    let message: String
}

final class ScriptHostContext: @unchecked Sendable {
    let scriptsDirectoryOverride: URL?

    init(scriptsDirectoryOverride: URL? = nil) {
        self.scriptsDirectoryOverride = scriptsDirectoryOverride
    }
}

func pacerHostFreeString(_ ptr: UnsafeMutablePointer<CChar>?) {
    free(ptr)
}

func pacerHostRunUserScript(
    _ userData: UnsafeMutableRawPointer?,
    _ scriptNamePtr: UnsafePointer<CChar>?,
    _ argsJsonPtr: UnsafePointer<CChar>?,
    _ timeoutSeconds: Double
) -> UnsafeMutablePointer<CChar>? {
    let scriptName = scriptNamePtr.map { String(cString: $0) } ?? ""
    let argsJson = argsJsonPtr.map { String(cString: $0) } ?? "[]"
    let args = (try? JSONDecoder().decode([String].self, from: Data(argsJson.utf8))) ?? []
    let ctx = userData.map { Unmanaged<ScriptHostContext>.fromOpaque($0).takeUnretainedValue() }

    let envelope: ScriptCallbackEnvelope
    do {
        let data = try UserScriptProvider.runUserUnixTaskSync(
            scriptName: scriptName,
            arguments: args,
            timeout: timeoutSeconds,
            scriptsDirectoryOverride: ctx?.scriptsDirectoryOverride
        )
        envelope = ScriptCallbackEnvelope(okBase64: data.base64EncodedString(), err: nil)
    } catch let err as ProviderError {
        let kind: String
        if err.message.contains("timed out") {
            kind = "timeout"
        } else if err.message.contains("sandbox") || err.message.contains("unavailable") {
            kind = "sandboxBlocked"
        } else {
            kind = "scriptFailed"
        }
        envelope = ScriptCallbackEnvelope(okBase64: nil, err: ScriptCallbackErr(kind: kind, message: err.message))
    } catch {
        envelope = ScriptCallbackEnvelope(okBase64: nil, err: ScriptCallbackErr(kind: "scriptFailed", message: error.localizedDescription))
    }

    let encoded = (try? JSONEncoder().encode(envelope)) ?? Data("{\"err\":{\"kind\":\"scriptFailed\",\"message\":\"encode error\"}}".utf8)
    let str = String(decoding: encoded, as: UTF8.self)
    return strdup(str)
}
