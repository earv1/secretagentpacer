import AppKit
import PacerCore

final class RustActionBox: NSObject {
    let action: UiAction

    init(_ action: UiAction) {
        self.action = action
    }
}

enum MenuBuilder {
    @MainActor
    static func populate(_ menu: NSMenu, from spec: MenuSpec, target: AnyObject) {
        menu.removeAllItems()
        for itemSpec in spec.items {
            menu.addItem(makeMenuItem(from: itemSpec, target: target))
        }
    }

    @MainActor
    private static func makeMenuItem(from spec: MenuItemSpec, target: AnyObject) -> NSMenuItem {
        switch spec {
        case .banner(let text, let color):
            let item = NSMenuItem(title: text, action: nil, keyEquivalent: "")
            item.isEnabled = false
            item.attributedTitle = NSAttributedString(string: text, attributes: [.foregroundColor: color.nsColor])
            return item

        case .info(let text, let color):
            let item = NSMenuItem(title: text, action: nil, keyEquivalent: "")
            item.isEnabled = false
            if let color {
                item.attributedTitle = NSAttributedString(string: text, attributes: [.foregroundColor: color.nsColor])
            }
            return item

        case .onboardingCard(let model):
            let item = NSMenuItem()
            item.view = OnboardingCardView(model: model)
            return item

        case .usageCard(let model):
            let item = NSMenuItem()
            item.view = UsageCardView(model: model)
            return item

        case .action(let action, let title, let keyEquivalent, let iconHint, let emphasized, let enabled, let checked):
            let item = NSMenuItem(
                title: title,
                action: #selector(StatusController.dispatchRustAction(_:)),
                keyEquivalent: keyEquivalent ?? ""
            )
            item.target = target
            item.representedObject = RustActionBox(action)
            item.isEnabled = enabled
            if let checked {
                item.state = checked ? .on : .off
            }
            if let iconHint {
                item.image = NSImage(systemSymbolName: iconHint, accessibilityDescription: nil)?
                    .withSymbolConfiguration(.init(paletteColors: [.controlAccentColor]))
            }
            if emphasized {
                item.attributedTitle = NSAttributedString(
                    string: title,
                    attributes: [.font: NSFont.menuFont(ofSize: 0).withWeight(.semibold)]
                )
            }
            return item

        case .submenu(let title, let enabled, let items):
            let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
            item.isEnabled = enabled
            let sub = NSMenu(title: title)
            sub.autoenablesItems = false
            for child in items {
                sub.addItem(makeMenuItem(from: child, target: target))
            }
            item.submenu = sub
            return item

        case .separator:
            return .separator()
        }
    }
}

private extension NSFont {
    func withWeight(_ weight: NSFont.Weight) -> NSFont {
        let desc = fontDescriptor.addingAttributes([.traits: [NSFontDescriptor.TraitKey.weight: weight]])
        return NSFont(descriptor: desc, size: pointSize) ?? self
    }
}
