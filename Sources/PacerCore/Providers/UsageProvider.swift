import Foundation

public protocol UsageProvider: Sendable {
    var meterID: MeterID { get }
    func fetch(now: Date) async throws -> UsageSnapshot
}
