import Foundation

// `execute` answers a name with no handler as `Unknown tool: <name>` before any replay, wait,
// depth or mode gate (a renamed tool's earlier name adds its current one, `LegacyNames`), and
// refuses a `list_*`/`find_*` argument its schema does not declare before the handler runs,
// naming the key and what the tool takes.

extension AgentServer {
    /// `Unknown tool: <name>` for a name with no handler, else nil; for a renamed tool's earlier
    /// name, `Unknown tool: <name> — <LegacyNames.renamedToolNote>`. `execute` asks it first, so a
    /// typo'd name is never answered by a gate that names a depth or a colour mode; the parity
    /// check at server start keeps `handlers` equal to the catalog.
    func unknownToolResult(_ tool: String) -> String? {
        guard Self.handlers[tool] == nil else { return nil }
        guard let note = LegacyNames.renamedToolNote(tool) else {
            return errorResult("Unknown tool: \(tool)")
        }
        return errorResult("Unknown tool: \(tool) — \(note)")
    }

    /// The read tools whose arguments are all optional filters or scopes, where an ignored key
    /// silently widens the answer (`find_layers {query}` matched every layer): they refuse an
    /// argument their schema does not declare.
    static func isStrictArgumentTool(_ tool: String) -> Bool {
        tool.hasPrefix("list_") || tool.hasPrefix("find_")
    }

    /// Each strict tool's declared arguments, read once from the catalog's `inputSchema`
    /// (`AgentPathGuard.catalogFailure` parses it the same way); empty when it does not parse,
    /// which the start-up check already refuses, and a tool missing from it is not checked.
    static let strictArgumentNames: [String: Set<String>] = {
        guard let catalog = try? AgentServer.shared.catalogJSON(),
              let tools = (try? JSONSerialization.jsonObject(with: Data(catalog.utf8)))
                as? [[String: Any]]
        else { return [:] }
        var names: [String: Set<String>] = [:]
        for tool in tools {
            guard let name = tool["name"] as? String, isStrictArgumentTool(name) else { continue }
            let schema = tool["inputSchema"] as? [String: Any] ?? [:]
            names[name] = Set((schema["properties"] as? [String: Any] ?? [:]).keys)
        }
        return names
    }()

    /// Refuses a strict tool's undeclared argument on the RAW call, before `execute` rewrites
    /// anything. `document_id` is always accepted (`list_actions` and other document-free tools
    /// are called with one).
    func refuseUndeclaredArguments(tool: String, arguments: [String: Any]) throws {
        guard Self.isStrictArgumentTool(tool),
              let declared = Self.strictArgumentNames[tool] else { return }
        let unknown = arguments.keys
            .filter { $0 != "document_id" && !declared.contains($0) }.sorted()
        guard !unknown.isEmpty else { return }
        throw undeclaredArgumentError(tool: tool, unknown: unknown, takes: Array(declared))
    }

    /// `<tool> has no argument "<k>" — it takes <the declared keys>.`, then `hint` when given:
    /// the one sentence every strict refusal uses.
    func undeclaredArgumentError(
        tool: String, unknown: [String], takes: [String], hint: String? = nil
    ) -> ToolError {
        let takesText = takes.isEmpty
            ? "it takes no arguments" : "it takes " + Self.joinedWithAnd(takes.sorted())
        var message = "\(tool) has no argument \(quoted(unknown)) — \(takesText)."
        if let hint { message += " " + hint }
        return ToolError(message: message)
    }

    /// `a`, `a and b`, `a, b and c`.
    static func joinedWithAnd(_ items: [String]) -> String {
        guard let last = items.last, items.count > 1 else { return items.first ?? "" }
        return items.dropLast().joined(separator: ", ") + " and " + last
    }
}
