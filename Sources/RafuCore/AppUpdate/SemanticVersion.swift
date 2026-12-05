import Foundation

/// A Semantic Versioning 2.0 version (`MAJOR.MINOR.PATCH[-PRERELEASE][+BUILD]`)
/// with the precedence order of the specification:
/// `0.1.30-beta` < `0.1.30` < `0.1.31-beta`.
///
/// Build metadata does not change precedence, so it is not kept: two
/// versions that differ only in build metadata are equal. A leading `v`
/// (the release tag form, `v0.1.30`) is accepted.
public struct SemanticVersion: Hashable, Comparable, Sendable, CustomStringConvertible {
    /// One dot-separated pre-release identifier.
    public enum Identifier: Hashable, Comparable, Sendable, CustomStringConvertible {
        case numeric(Int)
        case alphanumeric(String)

        /// Numeric identifiers compare as numbers and are lower than
        /// alphanumeric ones; alphanumeric identifiers compare in ASCII order.
        public static func < (lhs: Identifier, rhs: Identifier) -> Bool {
            switch (lhs, rhs) {
            case (.numeric(let left), .numeric(let right)): left < right
            case (.numeric, .alphanumeric): true
            case (.alphanumeric, .numeric): false
            case (.alphanumeric(let left), .alphanumeric(let right)):
                Array(left.utf8).lexicographicallyPrecedes(Array(right.utf8))
            }
        }

        public var description: String {
            switch self {
            case .numeric(let value): String(value)
            case .alphanumeric(let value): value
            }
        }
    }

    public let major: Int
    public let minor: Int
    public let patch: Int
    public let prerelease: [Identifier]

    public init(major: Int, minor: Int, patch: Int, prerelease: [Identifier] = []) {
        self.major = major
        self.minor = minor
        self.patch = patch
        self.prerelease = prerelease
    }

    /// Parses a version string. Returns nil when the string is not a valid
    /// Semantic Versioning 2.0 version.
    public init?(_ string: String) {
        var text = Substring(string)
        if text.first == "v" { text = text.dropFirst() }
        if let plus = text.firstIndex(of: "+") {
            let build = text[text.index(after: plus)...]
            guard Self.isValidIdentifierList(build, allowsLeadingZeros: true) else { return nil }
            text = text[..<plus]
        }
        var prerelease: [Identifier] = []
        if let dash = text.firstIndex(of: "-") {
            let tail = text[text.index(after: dash)...]
            guard Self.isValidIdentifierList(tail, allowsLeadingZeros: false) else { return nil }
            prerelease = tail.split(separator: ".", omittingEmptySubsequences: false).map {
                if let number = Self.numericValue($0) { return .numeric(number) }
                return .alphanumeric(String($0))
            }
            text = text[..<dash]
        }
        let core = text.split(separator: ".", omittingEmptySubsequences: false)
        guard core.count == 3,
            let major = Self.numericValue(core[0]),
            let minor = Self.numericValue(core[1]),
            let patch = Self.numericValue(core[2])
        else { return nil }
        self.init(major: major, minor: minor, patch: patch, prerelease: prerelease)
    }

    /// True when the version has a pre-release part (`0.1.30-beta`).
    public var isPrerelease: Bool { !prerelease.isEmpty }

    public var description: String {
        let core = "\(major).\(minor).\(patch)"
        guard isPrerelease else { return core }
        return core + "-" + prerelease.map(\.description).joined(separator: ".")
    }

    public static func < (lhs: SemanticVersion, rhs: SemanticVersion) -> Bool {
        if lhs.major != rhs.major { return lhs.major < rhs.major }
        if lhs.minor != rhs.minor { return lhs.minor < rhs.minor }
        if lhs.patch != rhs.patch { return lhs.patch < rhs.patch }
        switch (lhs.isPrerelease, rhs.isPrerelease) {
        case (false, false): return false
        case (true, false): return true
        case (false, true): return false
        case (true, true):
            for (left, right) in zip(lhs.prerelease, rhs.prerelease) where left != right {
                return left < right
            }
            return lhs.prerelease.count < rhs.prerelease.count
        }
    }

    /// A non-negative decimal number with no leading zero (`0` itself is valid).
    private static func numericValue(_ text: Substring) -> Int? {
        guard !text.isEmpty, text.allSatisfy(\.isASCIIDigit) else { return nil }
        guard text == "0" || text.first != "0" else { return nil }
        return Int(text)
    }

    /// Dot-separated, non-empty identifiers of `[0-9A-Za-z-]`. Numeric
    /// pre-release identifiers must not have a leading zero.
    private static func isValidIdentifierList(_ text: Substring, allowsLeadingZeros: Bool) -> Bool {
        let parts = text.split(separator: ".", omittingEmptySubsequences: false)
        return parts.allSatisfy { part in
            guard !part.isEmpty,
                part.allSatisfy({ $0.isASCIIDigit || $0.isASCIILetter || $0 == "-" })
            else { return false }
            if allowsLeadingZeros || !part.allSatisfy(\.isASCIIDigit) { return true }
            return numericValue(part) != nil
        }
    }
}

extension Character {
    fileprivate var isASCIIDigit: Bool { isASCII && isNumber }
    fileprivate var isASCIILetter: Bool { isASCII && isLetter }
}
