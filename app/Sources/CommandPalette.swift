import AppKit

/// The command palette's model: what a runnable command is, where the list
/// comes from, and how a query is scored against it.
///
/// Everything here is pure or read-only — the menu walk reads `NSApp.mainMenu`
/// and builds values, and the scoring is a function over
/// `(query, candidates)` with no state of its own. The panel that shows the
/// result lives in `CommandPaletteWindowController.swift`.
///
/// **Why a menu walk rather than a second list of commands.** Every command
/// this app has is already a menu item with a selector, a validation rule and
/// a title; a hand-kept palette catalogue would be a second statement of all
/// three and would rot on the next feature. The walk cannot go stale, and it
/// costs nothing: the main menu is built once at launch and never rebuilt, so
/// re-walking it on every open is always current.
struct CommandPaletteItem {
    /// The leaf title, exactly as the menu spells it — `Levels…`.
    let title: String
    /// The titles of the menus above it, outermost first — `["Image",
    /// "Adjustments"]`. The last one is what tells two rows of the same
    /// title apart (`CommandPalette.displayTitles`).
    let parents: [String]
    /// The whole path to it, for the row's second line, for rank 4 and as
    /// the key a recent command is remembered by —
    /// `Image ▸ Adjustments ▸ Levels…`.
    let path: String
    /// The item's key equivalent as a person reads it (`⇧⌘K`), empty when it
    /// has none.
    let shortcut: String
    /// Menu order, 0-based over the whole walk. The last tie-breaker, so two
    /// commands that score and measure identically still list in the order
    /// the menus put them in.
    let order: Int
    /// The item itself. It is passed back as `sender` when the command runs,
    /// because handlers read it — `setWorkingSpace(_:)` reads `tag`, the
    /// title-flipping items read their own title — and a synthesised stand-in
    /// would lie to them. Menu items live as long as the app, and the list is
    /// rebuilt on every open, so holding one costs nothing.
    let menuItem: NSMenuItem
    /// True for a command reached through the main menu's FIRST item, the
    /// application menu (About, Settings…, Hide, Quit). An empty query does
    /// not list them: they are what a person least often reaches for from a
    /// palette, and Return on a list that started with About would open it.
    let inAppMenu: Bool

    /// `title` and `path` normalised once, at walk time, so a keystroke costs
    /// only the comparison and never the normalisation.
    let normalizedTitle: String
    /// Where each of the title's words starts in `normalizedTitle`, as
    /// ascending Character offsets. Normalising drops the spaces, so the
    /// word boundaries are kept here, read from the raw title, for rank 3.
    let titleWordStarts: [Int]
    let normalizedPath: String

    /// The same two strings, and the title's word starts, with `&` read as
    /// the WORD "and", for the items that contain one; nil for the rest,
    /// which is nearly all of them.
    ///
    /// A query is scored against both forms and keeps the better score, so
    /// "Black & White…" answers to `blackwhite` (the `&` dropped, which is
    /// how a fast typist spells it) and to `black and white` (the `&` read
    /// aloud, which is how the command is spoken) alike. One normalisation
    /// cannot do both: dropping the `&` makes the candidate SHORTER than the
    /// spoken query, and no band of `score` can match a needle longer than
    /// its haystack.
    let expanded: (title: String, path: String, titleWordStarts: [Int])?

    init(title: String, parents: [String], shortcut: String, order: Int, menuItem: NSMenuItem,
         inAppMenu: Bool = false) {
        self.title = title
        self.parents = parents
        let path = (parents + [title]).joined(separator: " ▸ ")
        self.path = path
        self.shortcut = shortcut
        self.order = order
        self.menuItem = menuItem
        self.inAppMenu = inAppMenu
        let plain = CommandPalette.normalizeMarkingWordStarts(title)
        normalizedTitle = plain.text
        titleWordStarts = plain.wordStarts
        normalizedPath = CommandPalette.normalize(path)
        if path.contains("&") {
            let spoken = CommandPalette.normalizeMarkingWordStarts(
                title, readingAmpersandAsAnd: true)
            expanded = (
                title: spoken.text,
                path: CommandPalette.normalize(path, readingAmpersandAsAnd: true),
                titleWordStarts: spoken.wordStarts)
        } else {
            expanded = nil
        }
    }

    var action: Selector? { menuItem.action }
    var target: AnyObject? { menuItem.target }
}

/// How one candidate matched a query: which of `CommandPalette.score`'s four
/// bands, and the score inside it that orders the list.
struct CommandPaletteScore: Equatable {
    enum Band: Int { case titlePrefix = 1, titleSubstring, titleLetters, pathLetters }
    let band: Band
    let value: Int
}

enum CommandPalette {
    /// At most 20 rows, per the palette's matching rule: past that a list is
    /// no longer something a reader scans, and the answer is a longer query.
    static let maxRows = 20

    /// Menu nesting this walk will follow. The deepest menu in the app is
    /// three (`File ▸ Automate ▸ Batch…`); six is a defensive bound so a
    /// pathological or system-injected cycle cannot spin here.
    private static let maxDepth = 6

    // MARK: - The walk

    /// Every command that can run RIGHT NOW, in menu order.
    ///
    /// `NSMenu.update()` is what fills `isEnabled` in: with `autoenablesItems`
    /// (the default, and what this app relies on everywhere) an item's enabled
    /// state is the answer `validateUserInterfaceItem` / `validateMenuItem`
    /// gives, and that answer is only refreshed when the menu is updated. So
    /// each menu is updated before its items are read, exactly as opening it
    /// would.
    ///
    /// Disabled items are dropped rather than listed greyed out: the palette
    /// is a way to RUN something, and a list whose rows might do nothing when
    /// picked is worse than a shorter list.
    static func commands() -> [CommandPaletteItem] {
        var out: [CommandPaletteItem] = []
        guard let main = NSApp.mainMenu else { return out }
        main.update()
        // The menu bar holds only menus. Its FIRST item is always the
        // application menu, whatever it is titled, so that is how its
        // commands are marked (`CommandPaletteItem.inAppMenu`).
        for (index, item) in main.items.enumerated() {
            if item.isSeparatorItem || item.isHidden { continue }
            guard let submenu = item.submenu else { continue }
            collect(submenu, parents: [item.title], inAppMenu: index == 0, into: &out, depth: 1)
        }
        return out
    }

    private static func collect(
        _ menu: NSMenu, parents: [String], inAppMenu: Bool,
        into out: inout [CommandPaletteItem], depth: Int
    ) {
        guard depth < maxDepth else { return }
        menu.update()
        for item in menu.items {
            // A separator has no command; a hidden item is not offered by the
            // menu either (the app hides the alternate ⌘= Zoom In this way);
            // an alternate is the same command under a held modifier and
            // would list twice.
            if item.isSeparatorItem || item.isHidden || item.isAlternate { continue }
            if let submenu = item.submenu {
                // Recurse WITHOUT testing the parent's own enabled state:
                // AppKit derives a submenu parent's state from its children,
                // and the children are what this is after.
                collect(submenu, parents: parents + [item.title], inAppMenu: inAppMenu,
                        into: &out, depth: depth + 1)
                continue
            }
            guard item.isEnabled, let action = item.action, !item.title.isEmpty else { continue }
            // The palette itself is not one of its own rows: picking it from
            // the palette would re-open the palette that is already open.
            guard action != #selector(AppDelegate.showCommandPalette(_:)) else { continue }
            // AppKit runs File ▸ Open Recent and can leave it with a second Clear Menu beside the
            // app's own: one row. Only this command: two recent files of one name are two rows.
            if action == #selector(NSDocumentController.clearRecentDocuments(_:)),
                out.contains(where: { $0.action == action }) { continue }
            out.append(
                CommandPaletteItem(
                    title: item.title, parents: parents, shortcut: shortcutText(for: item),
                    order: out.count, menuItem: item, inAppMenu: inAppMenu))
        }
    }

    // MARK: - Matching

    /// The rows a query earns, best first, capped at `limit`.
    ///
    /// An EMPTY query lists the commands in `recent` first, in that order
    /// (menu paths, most recent first; a path no command has any more is
    /// skipped), then every other command in menu order except the
    /// application menu's (`CommandPaletteItem.inAppMenu`). It is not run
    /// through the scorer: under the rules below an empty query is a prefix
    /// of every title and would rank the app's commands by how short their
    /// names are, a meaningless list. What was run lately is the likeliest
    /// next pick, and menu order is the honest answer to "show me what is
    /// here"; About, Hide and Quit are left out because nobody opens a
    /// palette for them.
    ///
    /// A typed query that some title starts or contains (rank 1 or 2) lists
    /// only those: once a title holds the query, a title that merely has its
    /// letters scattered through it is noise, not a candidate.
    static func matches(
        for query: String, in items: [CommandPaletteItem], recent: [String] = [],
        limit: Int = maxRows
    ) -> [CommandPaletteItem] {
        let needle = normalize(query)
        guard !needle.isEmpty else { return recentFirst(items, recent: recent, limit: limit) }
        var scored: [(item: CommandPaletteItem, score: CommandPaletteScore)] = []
        for item in items {
            var best = score(
                query: needle, title: item.normalizedTitle,
                titleWordStarts: item.titleWordStarts, path: item.normalizedPath)
            // The `&`-as-"and" spelling, for the handful of titles that have
            // one: the better of the two scores wins, so neither spelling
            // costs the other a rank.
            if let expanded = item.expanded,
               let alternate = score(
                query: needle, title: expanded.title,
                titleWordStarts: expanded.titleWordStarts, path: expanded.path),
               alternate.value > (best?.value ?? Int.min)
            {
                best = alternate
            }
            guard let score = best else { continue }
            scored.append((item: item, score: score))
        }
        let holdsQuery: Set<CommandPaletteScore.Band> = [.titlePrefix, .titleSubstring]
        if scored.contains(where: { holdsQuery.contains($0.score.band) }) {
            scored.removeAll { !holdsQuery.contains($0.score.band) }
        }
        scored.sort { left, right in
            if left.score.value != right.score.value { return left.score.value > right.score.value }
            // A shorter title matched by the same amount is the more specific
            // command ("Crop" over "Crop to Selection"), and menu order is the
            // last word so the ordering is total and stable.
            if left.item.normalizedTitle.count != right.item.normalizedTitle.count {
                return left.item.normalizedTitle.count < right.item.normalizedTitle.count
            }
            return left.item.order < right.item.order
        }
        return scored.prefix(limit).map { $0.item }
    }

    /// The empty query's list (`matches`): the recent commands, then every
    /// other command outside the application menu, in menu order.
    private static func recentFirst(
        _ items: [CommandPaletteItem], recent: [String], limit: Int
    ) -> [CommandPaletteItem] {
        var out: [CommandPaletteItem] = []
        var listed = Set<Int>()
        for path in recent where out.count < limit {
            guard let index = items.firstIndex(where: { $0.path == path }),
                  !listed.contains(index) else { continue }
            out.append(items[index])
            listed.insert(index)
        }
        for index in items.indices where out.count < limit {
            guard !listed.contains(index), !items[index].inAppMenu else { continue }
            out.append(items[index])
        }
        return out
    }

    /// The score for one candidate, or nil when it does not match at all.
    ///
    /// `query`, `title` and `path` are already `normalize`d, and
    /// `titleWordStarts` are the title's word starts in it — that is what
    /// makes this a pure function over strings and what keeps a keystroke
    /// cheap.
    ///
    /// The four bands, strongest first:
    ///
    /// | Rank | Rule | Score |
    /// |---|---|---|
    /// | 1 | the query STARTS the title | `1000 − title.count` |
    /// | 2 | the query is inside the title | `800 − offset` |
    /// | 3 | its letters in order in the title | best `500 + 25 × hits − slack − first` |
    /// | 4 | …in order in the full path | `200 − slack` |
    ///
    /// where `slack` is `span − query.count`, how much filler the letters had
    /// to jump over, and `hits` is how many of the query's letters land on
    /// the start of one of the title's words. Rank 3 takes the best of every
    /// way the letters can be placed in order; rank 4 the earliest.
    ///
    /// The bands are 200 apart so a weaker kind of match essentially never
    /// outranks a stronger one; the arithmetic inside a band is what orders
    /// it — a shorter title wins a prefix tie ("Crop" before "Crop to
    /// Selection"), an earlier hit wins a substring tie, and letters on word
    /// starts, then a tighter, earlier run, win a subsequence tie ("is" puts
    /// Image Size… above Inverse). `matches` lists ranks 3 and 4 only when no
    /// candidate reached rank 1 or 2.
    static func score(
        query: String, title: String, titleWordStarts: [Int], path: String
    ) -> CommandPaletteScore? {
        // `matches` never asks with an empty query — it lists the recent and
        // menu-order commands instead — but a scorer that answered nil for
        // one would be lying: everything matches nothing.
        guard !query.isEmpty else { return CommandPaletteScore(band: .titlePrefix, value: 0) }
        let needle = Array(query)
        let titleChars = Array(title)
        if title.hasPrefix(query) {
            return CommandPaletteScore(band: .titlePrefix, value: 1000 - titleChars.count)
        }
        if let offset = firstOccurrence(of: needle, in: titleChars) {
            return CommandPaletteScore(band: .titleSubstring, value: 800 - offset)
        }
        if let value = lettersScore(of: needle, in: titleChars, wordStarts: titleWordStarts) {
            return CommandPaletteScore(band: .titleLetters, value: value)
        }
        if let run = subsequence(of: needle, in: Array(path)) {
            return CommandPaletteScore(band: .pathLetters, value: 200 - (run.span - needle.count))
        }
        return nil
    }

    /// What one of the query's letters earns in rank 3 by landing on the
    /// start of a title's word. A person types a command's initials ("is"
    /// for Image Size…) far more often than letters from inside its words,
    /// so a word-start letter must outweigh the characters it skips to get
    /// there: 25 is longer than nearly every word in a menu title, so a
    /// placement on two initials beats a tighter one on one. Rank 3 never
    /// has to stay below rank 2's 800, because `matches` drops rank 3
    /// whenever a title holds the query.
    private static let wordStartWeight = 25

    /// Rank 3's score: the best `500 + wordStartWeight × hits − (last −
    /// (query.count − 1))` over every placement of `needle`'s characters in
    /// order in `title`, where `last` is the last one's index (`last −
    /// (query.count − 1)` is `slack + first`). Nil when the letters are not
    /// all there in order.
    ///
    /// One pass per query character: `best[i]` is the most word-start hits a
    /// placement of the characters so far can have with the current one at
    /// `i`, and the running maximum over earlier indices carries it forward.
    /// The penalty depends only on `last`, so the answer is the best of
    /// `best[i] − i` at the end. A title is a few dozen characters and a
    /// query a few, so this is a few hundred steps.
    private static func lettersScore(
        of needle: [Character], in title: [Character], wordStarts: [Int]
    ) -> Int? {
        guard !needle.isEmpty, needle.count <= title.count else { return nil }
        var isStart = [Bool](repeating: false, count: title.count)
        for start in wordStarts where start >= 0 && start < title.count { isStart[start] = true }
        let none = Int.min
        var best = title.indices.map { index -> Int in
            guard title[index] == needle[0] else { return none }
            return isStart[index] ? wordStartWeight : 0
        }
        for character in needle.dropFirst() {
            var next = [Int](repeating: none, count: title.count)
            var before = none
            for index in title.indices {
                if before != none, title[index] == character {
                    next[index] = before + (isStart[index] ? wordStartWeight : 0)
                }
                before = max(before, best[index])
            }
            best = next
        }
        var answer: Int?
        for index in title.indices where best[index] != none {
            let value = 500 + best[index] - (index - (needle.count - 1))
            answer = max(answer ?? value, value)
        }
        return answer
    }

    /// The titles the rows show: a title that two or more of `rows` share
    /// gets the menu it sits in after a dash ("Levels… — Adjustments",
    /// "Levels… — New Adjustment Layer"), and where two of those also share
    /// that menu, the whole menu path above it ("Levels… — Image ▸
    /// Adjustments"). A unique title, and a row with no menu above it, is
    /// shown as it is. The path line under each row says the same thing,
    /// but in small 10 pt type a reader skims past.
    static func displayTitles(for rows: [CommandPaletteItem]) -> [String] {
        var titles: [String: Int] = [:]
        var menus: [String: Int] = [:]
        func menuKey(_ row: CommandPaletteItem) -> String? {
            row.parents.last.map { row.title + "\u{0}" + $0 }
        }
        for row in rows { titles[row.title, default: 0] += 1 }
        for row in rows where titles[row.title, default: 0] > 1 {
            if let key = menuKey(row) { menus[key, default: 0] += 1 }
        }
        return rows.map { row in
            guard titles[row.title, default: 0] > 1, let key = menuKey(row),
                  let parent = row.parents.last else { return row.title }
            let qualifier =
                menus[key, default: 0] > 1 ? row.parents.joined(separator: " ▸ ") : parent
            return "\(row.title) — \(qualifier)"
        }
    }

    /// Lower-cased, whitespace removed, and the three characters menus use as
    /// punctuation rather than as words stripped: the `…` that marks a dialog,
    /// the `▸` this file joins paths with, and the `&` of "Black & White",
    /// which turns a query of `black & white` into `blackwhite`.
    ///
    /// `readingAmpersandAsAnd` writes the word instead of dropping the sign,
    /// which is the SECOND candidate a `&` title is indexed under
    /// (`CommandPaletteItem.expanded`) so that `black and white` — the way
    /// the command is spoken — finds it too. A query is always normalised
    /// the plain way: a typed `&` and a typed "and" then land on the two
    /// candidates respectively, and each finds its own.
    static func normalize(_ text: String, readingAmpersandAsAnd: Bool = false) -> String {
        normalizeMarkingWordStarts(text, readingAmpersandAsAnd: readingAmpersandAsAnd).text
    }

    /// `normalize`, plus where each word starts in its result, as Character
    /// offsets. A word starts at the first character a letter or digit
    /// writes when the raw character before it is absent or neither (a
    /// space, a slash, a dash), and at the `a` of an "and" written for a `&`.
    /// Each character is lower-cased on its own, so every offset is known as
    /// it is written.
    static func normalizeMarkingWordStarts(
        _ text: String, readingAmpersandAsAnd: Bool = false
    ) -> (text: String, wordStarts: [Int]) {
        var out: [Character] = []
        out.reserveCapacity(text.count)
        var starts: [Int] = []
        var previous: Character?
        for raw in text {
            defer { previous = raw }
            if raw == "&" {
                if readingAmpersandAsAnd {
                    starts.append(out.count)
                    out.append(contentsOf: "and")
                }
                continue
            }
            let isWordCharacter = raw.isLetter || raw.isNumber
            let startsWord =
                isWordCharacter && !(previous.map { $0.isLetter || $0.isNumber } ?? false)
            var wrote = false
            for character in raw.lowercased()
            where !character.isWhitespace && !stripped.contains(character) {
                if startsWord && !wrote { starts.append(out.count) }
                out.append(character)
                wrote = true
            }
        }
        return (text: String(out), wordStarts: starts)
    }

    private static let stripped: Set<Character> = ["…", "▸", "&"]

    /// The first index at which `needle` appears contiguously in `haystack`,
    /// or nil. Naive on purpose: the whole menu is a few hundred titles of a
    /// few dozen characters, so the simple loop is both fast enough and
    /// readable.
    private static func firstOccurrence(of needle: [Character], in haystack: [Character]) -> Int? {
        guard !needle.isEmpty, needle.count <= haystack.count else { return nil }
        for start in 0...(haystack.count - needle.count) {
            var matched = true
            for offset in 0..<needle.count where haystack[start + offset] != needle[offset] {
                matched = false
                break
            }
            if matched { return start }
        }
        return nil
    }

    /// Where `needle`'s characters appear IN ORDER inside `haystack`: the
    /// index of the first one and how many characters the run spans.
    ///
    /// Greedy from the left, so it reports the EARLIEST match rather than the
    /// tightest one. That is deterministic, is one pass, and is what the
    /// scoring wants anyway — an early match is the one a reader was typing
    /// towards.
    private static func subsequence(
        of needle: [Character], in haystack: [Character]
    ) -> (first: Int, span: Int)? {
        guard !needle.isEmpty else { return nil }
        var matched = 0
        var first = -1
        var last = -1
        for (index, character) in haystack.enumerated() where character == needle[matched] {
            if first < 0 { first = index }
            matched += 1
            if matched == needle.count {
                last = index
                break
            }
        }
        guard matched == needle.count, first >= 0 else { return nil }
        return (first: first, span: last - first + 1)
    }

    // MARK: - Key equivalents

    /// A menu item's key equivalent the way the menu itself draws it, so the
    /// palette teaches the shortcut while it runs the command.
    static func shortcutText(for item: NSMenuItem) -> String {
        shortcutText(key: item.keyEquivalent, modifiers: item.keyEquivalentModifierMask)
    }

    /// The same drawing from a bare pair, so `ShortcutChord.display` and the
    /// palette's row cannot spell one chord two ways.
    static func shortcutText(key: String, modifiers: NSEvent.ModifierFlags) -> String {
        guard !key.isEmpty else { return "" }
        // AppKit takes an UPPERCASE key equivalent as implying Shift even when
        // the mask does not say so, and the menu draws ⇧ for it; matching that
        // keeps the palette's hint identical to the menu's.
        let uppercased = key.count == 1 && (key.first?.isUppercase ?? false)
        var out = ""
        if modifiers.contains(.control) { out += "⌃" }
        if modifiers.contains(.option) { out += "⌥" }
        if modifiers.contains(.shift) || uppercased { out += "⇧" }
        if modifiers.contains(.command) { out += "⌘" }
        return out + displayKey(key)
    }

    /// The printable name of a key equivalent character. The named ones are
    /// the keys this app actually binds (⌫ for Clear, the arrows, Return and
    /// Escape, and the function keys — ⇧F5 is Edit ▸ Fill…); anything else
    /// is a letter or a symbol and prints as itself.
    private static func displayKey(_ key: String) -> String {
        // NSF1FunctionKey…NSF19FunctionKey are U+F704…U+F716, in order.
        if key.unicodeScalars.count == 1, let scalar = key.unicodeScalars.first,
           (0xF704...0xF716).contains(scalar.value) {
            return "F\(scalar.value - 0xF704 + 1)"
        }
        switch key {
        case "\u{8}", "\u{7f}": return "⌫"
        case "\u{1b}": return "⎋"
        case "\r", "\n": return "↩"
        case "\t": return "⇥"
        case " ": return "Space"
        case "\u{f700}": return "↑"
        case "\u{f701}": return "↓"
        case "\u{f702}": return "←"
        case "\u{f703}": return "→"
        default: return key.uppercased()
        }
    }
}
