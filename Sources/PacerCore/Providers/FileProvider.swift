import Foundation

/// Reads a universal `PacerPayload` JSON file from disk.
/// Works in both Direct builds and Mac App Store Sandbox (for files inside the user-authorized folder).
public struct FileProvider: UsageProvider {
    public let meterID: MeterID
    public let fileURL: URL
    public let sourceLabel: String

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
