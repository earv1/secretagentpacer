import Foundation

public struct Thresholds: Equatable, Codable, Sendable {
    public var amberProjected: Double
    public var redProjected: Double
    public var redUsed: Double
    public var staleAfter: TimeInterval
    public var minElapsedFraction: Double
    public var refreshInterval: TimeInterval

    public static let `default` = Thresholds(
        amberProjected: 60,
        redProjected: 100,
        redUsed: 90,
        staleAfter: 1800,
        minElapsedFraction: 0.05,
        refreshInterval: 300
    )

    public init(amberProjected: Double = 60,
                redProjected: Double = 100,
                redUsed: Double = 90,
                staleAfter: TimeInterval = 1800,
                minElapsedFraction: Double = 0.05,
                refreshInterval: TimeInterval = 300) {
        self.amberProjected = amberProjected
        self.redProjected = redProjected
        self.redUsed = redUsed
        self.staleAfter = staleAfter
        self.minElapsedFraction = minElapsedFraction
        self.refreshInterval = refreshInterval
    }
}
