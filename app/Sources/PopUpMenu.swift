import AppKit

/// The one way a custom control pops a menu: the options bar's pop-ups and
/// quick-value chevrons and the tool rail's group menus all call `show`, so a
/// probe can replace it with a recorder and read the menu a press built
/// without a real menu ever tracking. The default pops `menu` at `point` in
/// `view`'s coordinates, which blocks until the menu closes.
enum PopUpMenu {
    static var show: (_ menu: NSMenu, _ point: NSPoint, _ view: NSView) -> Void = {
        menu, point, view in
        menu.popUp(positioning: nil, at: point, in: view)
    }
}
