import XCTest

/// Plays the minimal game with a finger and leaves it once. `scripts/play_ios.py` starts the game,
/// looks at the screen meanwhile and reads the answer.
final class Fingers: XCTestCase {
    /// The game never rests, which XCTest waits for before it touches an application. The home
    /// screen does, and a finger placed through it lands on whatever is in front.
    let screen = XCUIApplication(bundleIdentifier: "com.apple.springboard")
    let game = XCUIApplication(bundleIdentifier: "engine.forja.minimal")
    /// The folder where `scripts/play_ios.py` makes a file with the name of a step once it has seen
    /// the game under the finger in it.
    let seen = ProcessInfo.processInfo.environment["SEEN"]!
    /// The part of the screen under the stick that the line at the bottom of an iPhone takes.
    let bottomMargin = 34.0

    func testPlay() {
        say("ready")
        XCTAssert(game.wait(for: .runningForeground, timeout: 300), "the game did not start")
        pushRightUntilSeen(in: "ready")
        say("left")
        XCUIDevice.shared.press(.home)
        Thread.sleep(forTimeInterval: 3)
        game.activate()
        say("returned")
        pushRightUntilSeen(in: "returned")
        say("won")
        for _ in 0..<20 where game.state != .notRunning {
            push(x: 0, y: -1)
        }
        say("finished")
    }

    /// The first coin is two seconds to the right. The game takes a while to open its window, and
    /// misses a finger that lands before.
    private func pushRightUntilSeen(in step: String) {
        let file = seen + "/" + step
        for _ in 0..<120 where game.state != .notRunning && !FileManager.default.fileExists(atPath: file) {
            push(x: 1, y: 0)
        }
        XCTAssert(game.state != .notRunning, "the game ended before it was seen")
    }

    /// The stick is 0.3 from the lower left corner.
    private func push(x: Double, y: Double) {
        let size = screen.frame.size
        let shorter = min(size.width, size.height)
        let corner = screen.coordinate(withNormalizedOffset: .zero)
        let (left, top) = (0.3 * shorter, size.height - bottomMargin - 0.3 * shorter)
        let middle = corner.withOffset(CGVector(dx: left, dy: top))
        let edge = corner.withOffset(CGVector(dx: left + x * 0.5 * shorter, dy: top + y * 0.5 * shorter))
        middle.press(forDuration: 0, thenDragTo: edge, withVelocity: .fast, thenHoldForDuration: 2)
    }

    private func say(_ step: String) {
        print("STEP \(step)")
        fflush(stdout)
    }
}
