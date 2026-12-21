import Foundation

/// Reads a universal `PacerPayload` JSON file from disk.
/// Works in both Direct builds and Mac App Store Sandbox (for files inside the user-authorized folder).
public struct FileProvider: UsageProvider, ConfigurableProvider {
    public static let sourceType: MeterSourceType = .file
    public let meterID: MeterID
    public let fileURL: URL
    public let sourceLabel: String

    public static func make(for meter: MeterConfig, context: ProviderFactoryContext) -> any UsageProvider {
        guard let rawPath = meter.source.path?.trimmingCharacters(in: .whitespacesAndNewlines), !rawPath.isEmpty else {
            return InvalidMeterProvider(meterID: meter.id, message: "Meter \"\(meter.id.rawValue)\" is missing source.path")
        }
        let expanded = PacerConfig.expandPath(rawPath, relativeTo: context.configBaseDir, home: context.home)
        return FileProvider(
            meterID: meter.id,
            fileURL: URL(fileURLWithPath: expanded),
            sourceLabel: meter.source.sourceLabel ?? "file"
        )
    }

    public init(meterID: MeterID, fileURL: URL, sourceLabel: String = "file") {
        self.meterID = meterID
        self.fileURL = fileURL
        self.sourceLabel = sourceLabel
    }

    public func fetch(now: Date) async throws -> UsageSnapshot {
        let data: Data
        do {
            data = try Data(contentsOf: fileURL)
        } catch {
            throw ProviderError("Could not read file \(fileURL.path): \(error.localizedDescription)")
        }
        var snapshot = try PacerPayload.parse(data, meterID: meterID, defaultSource: sourceLabel, now: now)
        if snapshot.observedAt == now,
           let attrs = try? FileManager.default.attributesOfItem(atPath: fileURL.path),
           let modDate = attrs[.modificationDate] as? Date {
            // Only use file mtime if observedAt wasn't explicitly set in JSON.
            if let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
               root["observedAt"] == nil && root["observed_at"] == nil {
                snapshot.observedAt = modDate
            }
        }
        return snapshot
    }
}
