import Foundation

/// What Chat Settings' key check found (designs/assistant-helper.md, AH-8).
enum AssistantKeyCheckOutcome: Equatable {
    /// The API took the key.
    case accepted
    /// The API refused it (401 or 403): `message` is the helper's `API error <status>: …`.
    case refused(message: String)
    /// No verdict (offline, timed out, another status, the helper gone): the key is saved anyway.
    case unchecked(reason: String)

    /// The outcome a helper event gives: a `key_check`, or an `error` (the helper stopped
    /// before it answered); nil for any other event.
    init?(event: [String: Any]) {
        switch event["type"] as? String {
        case "key_check":
            let message = event["message"] as? String ?? "no reason was given"
            if event["ok"] as? Bool == true {
                self = .accepted
            } else if let status = event["status"] as? Int, status == 401 || status == 403 {
                self = .refused(message: message)
            } else {
                self = .unchecked(reason: message)
            }
        case "error":
            self = .unchecked(reason: "the assistant helper stopped before answering")
        default:
            return nil
        }
    }
}

/// One key check: a short-lived helper (`AssistantHelperSession.startKeyCheck`) asked
/// `check_key`, its one answer handed to `completion` on main, never inside `start`, and
/// then the helper closed. Without an answer in `timeout` the outcome is unchecked.
final class AssistantKeyCheck {
    /// The helper gives the API 10 s (`AgentSession.keyCheckTimeout`); this covers its launch too.
    static let timeout: TimeInterval = 20

    private var session: AssistantHelperSession?
    private var completion: ((AssistantKeyCheckOutcome) -> Void)?
    private var timer: Timer?

    private init(completion: @escaping (AssistantKeyCheckOutcome) -> Void) {
        self.completion = completion
    }

    deinit {
        timer?.invalidate()
        session?.close()
    }

    static func start(
        apiKey: String, completion: @escaping (AssistantKeyCheckOutcome) -> Void
    ) -> AssistantKeyCheck {
        let check = AssistantKeyCheck(completion: completion)
        switch AssistantHelperSession.startKeyCheck(apiKey: apiKey) {
        case .success(let session):
            check.session = session
            session.onEvent = { [weak check] event in check?.received(event) }
            let timer = Timer(timeInterval: timeout, repeats: false) { [weak check] _ in
                check?.finish(.unchecked(reason: "the check timed out"))
            }
            RunLoop.main.add(timer, forMode: .common)
            check.timer = timer
        case .failure(let error):
            RunLoop.main.perform(inModes: [.common]) {
                check.finish(.unchecked(reason: error.message))
            }
        }
        return check
    }

    /// Stops the check; `completion` never runs.
    func cancel() {
        completion = nil
        stop()
    }

    private func received(_ event: [String: Any]) {
        guard let outcome = AssistantKeyCheckOutcome(event: event) else { return }
        finish(outcome)
    }

    private func finish(_ outcome: AssistantKeyCheckOutcome) {
        guard let completion else { return }
        self.completion = nil
        stop()
        completion(outcome)
    }

    private func stop() {
        timer?.invalidate()
        timer = nil
        session?.close()
        session = nil
    }
}
