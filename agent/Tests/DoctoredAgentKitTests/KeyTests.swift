import Anthropic
import DoctoredAgentKit
import XCTest

/// A refused key: the status on a turn's error, and `check_key`.
final class KeyTests: XCTestCase {
    private static let unauthorized = ScriptedAPI.Reply.status(
        401, body: #"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#)
    private static let forbidden = ScriptedAPI.Reply.status(
        403, body: #"{"type":"error","error":{"type":"permission_error","message":"no access to this model"}}"#)
    private static let page = ScriptedAPI.Reply.status(
        200, body: #"{"data":[{"type":"model","id":"claude-opus-5-5"}],"has_more":false,"first_id":null,"last_id":null}"#)

    func testA401TurnErrorCarriesItsStatus() async {
        let h = Harness(ScriptedAPI([Self.unauthorized]))
        await h.configure()
        await h.turn("Hi")
        XCTAssertEqual(h.sink.lastTurn, [
            .turnStarted, .error("API error 401: invalid x-api-key", status: 401), .turnFinished,
        ])
        XCTAssertEqual(h.api.requests.count, 1)  // never retried
    }

    func testA403TurnErrorCarriesItsStatus() async {
        let h = Harness(ScriptedAPI([Self.forbidden]))
        await h.configure()
        await h.turn("Hi")
        XCTAssertEqual(h.sink.lastTurn, [
            .turnStarted, .error("API error 403: no access to this model", status: 403), .turnFinished,
        ])
        XCTAssertEqual(h.api.requests.count, 1)
    }

    /// Writes one `check_key` and waits for its answer.
    private func check(_ h: Harness, key: String = "sk-ant-typed") async -> [HelperEvent] {
        await h.line(HostMessage.checkKey(apiKey: key, apiBase: "http://127.0.0.1:9").json)
        await h.sink.waitUntil { $0.contains { if case .keyCheck = $0 { true } else { false } } }
        return h.sink.events.filter { if case .keyCheck = $0 { true } else { false } }
    }

    /// The key check's requests: `GET /v1/models?limit=1`.
    private func checkRequests(_ api: ScriptedAPI) -> [HTTPRequest] {
        api.gets.filter { $0.url.path == "/v1/models" }
    }

    func testAnAcceptedKeyMakesOneModelsRequestWithTheTypedKey() async {
        let h = Harness(ScriptedAPI(models: Self.page))
        await h.configure()
        let answers = await check(h)
        XCTAssertEqual(answers, [.keyCheck(.accepted)])
        let requests = checkRequests(h.api)
        XCTAssertEqual(requests.count, 1)
        XCTAssertEqual(requests.first?.url.query, "limit=1")
        // The typed key, not configure's.
        XCTAssertEqual(requests.first?.headers["authorization"], "Bearer sk-ant-typed")
        XCTAssertEqual(h.api.requests.count, 0)  // no Messages request
    }

    func testARefusedKeyAnswersItsStatus() async {
        for (reply, status, message) in [(Self.unauthorized, 401, "API error 401: invalid x-api-key"),
                                         (Self.forbidden, 403, "API error 403: no access to this model")]
        {
            let h = Harness(ScriptedAPI(models: reply))
            let answers = await check(h)
            XCTAssertEqual(answers, [.keyCheck(.failed(status: status, message: message))])
            XCTAssertEqual(checkRequests(h.api).count, 1)
        }
    }

    func testAnOverloadedCheckIsNotRetried() async {
        let h = Harness(ScriptedAPI(models: .status(
            529, body: #"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#)))
        let answers = await check(h)
        XCTAssertEqual(answers, [.keyCheck(.failed(status: 529, message: "API error 529: Overloaded"))])
        XCTAssertEqual(checkRequests(h.api).count, 1)
        XCTAssertEqual(h.api.sleeps, [])
    }

    func testAnUnreachableAPIHasNoStatus() async {
        let h = Harness(ScriptedAPI(models: .unreachable))
        let answers = await check(h)
        XCTAssertEqual(answers, [.keyCheck(.failed(status: nil, message: "API error: Connection error."))])
        XCTAssertEqual(checkRequests(h.api).count, 1)
    }

    func testACheckBeforeConfigureChangesNothing() async {
        let h = Harness(ScriptedAPI(models: Self.page))
        let answers = await check(h)
        XCTAssertEqual(answers, [.keyCheck(.accepted)])
        await h.line(HostMessage.send(text: "Hi").json)
        XCTAssertEqual(h.sink.events, [.keyCheck(.accepted), .error("The assistant helper was not configured.")])
    }

    func testACancelWrittenStraightAfterASendEndsThatTurn() async {
        // The app may write `cancel` before the helper's turn_started reaches it.
        let h = Harness(ScriptedAPI([.sse([SSE.messageStart()], hang: true)]))
        await h.configure()
        await h.line(HostMessage.send(text: "Hi").json)
        await h.line(HostMessage.cancel.json)
        await h.sink.waitUntil { $0.contains(.turnFinished) }
        XCTAssertEqual(h.sink.lastTurn, [.turnStarted, .turnFinished])
        XCTAssertEqual(h.sink.errors, [])
        let history = await h.history
        XCTAssertEqual(RawJSON.array(history).serializedString, #"[{"role":"user","content":[{"type":"text","text":"Hi"}]}]"#)
    }
}
