import AppKit
import SwiftUI

/// An icon that is either an SF Symbol or one of Rafu's own line marks.
///
/// A string literal is an SF Symbol name, so every call site that passed
/// `"terminal"` keeps compiling. Rafu's marks live in
/// `Resources/RafuGlyphs/` as 24 x 24 SVGs drawn with `currentColor`.
///
/// Draw one with `RafuGlyphImage` (it takes the font, the foreground style
/// and the selection tint like an SF Symbol) or, inside an `NSMenu` (a
/// SwiftUI `Menu`, a context menu, a `TabView` tab item), with `menuImage`.
/// An SVG `NSImage` draws at 1 x 1 pt in a menu, so `menuImage` is a
/// template image with an explicit size.
nonisolated enum RafuGlyph: Hashable, Sendable, ExpressibleByStringLiteral {
    case system(String)
    case custom(String)

    init(stringLiteral value: String) {
        self = .system(value)
    }

    /// "agent head with thread": Start Agent, the Agent Terminal sheet, the
    /// agent-terminal process kind.
    static let agent = RafuGlyph.custom("agents-head-thread")

    /// "darn diamond": every Ensemble surface.
    static let ensemble = RafuGlyph.custom("ensemble-darn-diamond")

    /// Every custom mark. A test loads each one from the bundle.
    static let allCustom: [RafuGlyph] = [.agent, .ensemble]
}

/// Loads and caches Rafu's own SVG marks. Each image is built once per name
/// and size; `body` only reads the cache.
enum RafuGlyphAssets {
    static let subdirectory = "RafuGlyphs"
    /// The marks are drawn on a 24-unit grid with about 2.4 units of margin.
    /// SF Symbols fill their image bounds, so the mark is drawn from a
    /// 19.5-unit window to match an SF Symbol's visual size.
    static let visibleUnits: CGFloat = 19.5
    /// Menu items take a fixed-size image. 16 pt matches an SF Symbol in a
    /// 13 pt menu font.
    static let menuSide: CGFloat = 16
    /// The SwiftUI path scales one large image down, which stays sharp.
    static let viewSide: CGFloat = 64

    private static var sources: [String: NSImage?] = [:]
    private static var sized: [String: NSImage] = [:]

    /// The raw SVG image, or `nil` when the resource is missing.
    static func source(named name: String) -> NSImage? {
        if let cached = sources[name] { return cached }
        let candidates = [
            Bundle.main.url(forResource: name, withExtension: "svg", subdirectory: subdirectory),
            URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
                .appending(path: "Resources/\(subdirectory)/\(name).svg"),
        ]
        let image = candidates.compactMap { $0 }.compactMap(NSImage.init(contentsOf:)).first
        sources[name] = image
        return image
    }

    /// A template image of `side` x `side` points. It draws the vector
    /// source on demand, so it is sharp at every backing scale.
    static func image(named name: String, side: CGFloat) -> NSImage? {
        let key = "\(name)@\(side)"
        if let cached = sized[key] { return cached }
        guard let source = source(named: name) else { return nil }
        let image = NSImage(size: NSSize(width: side, height: side), flipped: false) { rect in
            let drawn = rect.width * 24 / visibleUnits
            let inset = (rect.width - drawn) / 2
            source.draw(
                in: NSRect(x: rect.minX + inset, y: rect.minY + inset, width: drawn, height: drawn),
                from: .zero, operation: .sourceOver, fraction: 1)
            return true
        }
        image.isTemplate = true
        sized[key] = image
        return image
    }
}

extension RafuGlyph {
    /// A fixed-size image for menu items and tab items. A custom mark whose
    /// resource is missing falls back to `fallbackSymbolName`.
    var menuImage: Image {
        switch self {
        case .system(let name):
            Image(systemName: name)
        case .custom(let name):
            if let image = RafuGlyphAssets.image(named: name, side: RafuGlyphAssets.menuSide) {
                Image(nsImage: image).renderingMode(.template)
            } else {
                Image(systemName: fallbackSymbolName)
            }
        }
    }

    /// The SF Symbol drawn if a custom resource cannot be loaded.
    var fallbackSymbolName: String {
        switch self {
        case .system(let name): name
        case .custom: "questionmark.square.dashed"
        }
    }
}

/// Draws a `RafuGlyph` like an SF Symbol. A custom mark sits over a hidden
/// SF Symbol of the same font, so it takes that symbol's size and baseline
/// in a `Label`, and follows `.font`, `.imageScale` and Dynamic Type.
struct RafuGlyphImage: View {
    let glyph: RafuGlyph

    /// The hidden symbol that sets the mark's frame. `square` fills the
    /// symbol em box like most line glyphs do.
    static let placeholderSymbol = "square"

    init(_ glyph: RafuGlyph) {
        self.glyph = glyph
    }

    var body: some View {
        switch glyph {
        case .system(let name):
            Image(systemName: name)
        case .custom(let name):
            if let image = RafuGlyphAssets.image(named: name, side: RafuGlyphAssets.viewSide) {
                Image(systemName: Self.placeholderSymbol)
                    .hidden()
                    .overlay {
                        Image(nsImage: image)
                            .renderingMode(.template)
                            .resizable()
                            .scaledToFit()
                    }
                    .accessibilityHidden(true)
            } else {
                Image(systemName: glyph.fallbackSymbolName)
            }
        }
    }
}

extension Label where Title == Text, Icon == RafuGlyphImage {
    init(_ titleKey: LocalizedStringKey, glyph: RafuGlyph) {
        self.init {
            Text(titleKey)
        } icon: {
            RafuGlyphImage(glyph)
        }
    }

    @_disfavoredOverload
    init<S: StringProtocol>(_ title: S, glyph: RafuGlyph) {
        self.init {
            Text(title)
        } icon: {
            RafuGlyphImage(glyph)
        }
    }
}

extension Label where Title == Text, Icon == Image {
    /// A label whose icon is a plain `Image`, for menu items: an `NSMenu`
    /// keeps only an `Image` icon.
    init(_ titleKey: LocalizedStringKey, menuGlyph: RafuGlyph) {
        self.init {
            Text(titleKey)
        } icon: {
            menuGlyph.menuImage
        }
    }

    @_disfavoredOverload
    init<S: StringProtocol>(_ title: S, menuGlyph: RafuGlyph) {
        self.init {
            Text(title)
        } icon: {
            menuGlyph.menuImage
        }
    }
}

extension Button where Label == SwiftUI.Label<Text, RafuGlyphImage> {
    init(_ titleKey: LocalizedStringKey, glyph: RafuGlyph, action: @escaping () -> Void) {
        self.init(action: action) { SwiftUI.Label(titleKey, glyph: glyph) }
    }

    @_disfavoredOverload
    init<S: StringProtocol>(_ title: S, glyph: RafuGlyph, action: @escaping () -> Void) {
        self.init(action: action) { SwiftUI.Label(title, glyph: glyph) }
    }
}

extension Button where Label == SwiftUI.Label<Text, Image> {
    /// A menu item button. Use inside `Menu` and `.contextMenu`.
    init(_ titleKey: LocalizedStringKey, menuGlyph: RafuGlyph, action: @escaping () -> Void) {
        self.init(action: action) { SwiftUI.Label(titleKey, menuGlyph: menuGlyph) }
    }

    @_disfavoredOverload
    init<S: StringProtocol>(_ title: S, menuGlyph: RafuGlyph, action: @escaping () -> Void) {
        self.init(action: action) { SwiftUI.Label(title, menuGlyph: menuGlyph) }
    }
}
