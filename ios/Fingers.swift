import XCTest

/// Plays the minimal game with a finger and leaves it once. `scripts/play_ios.py` starts the game,
/// looks at the screen meanwhile and reads the answer.
final class Fingers: XCTestCase {
    /// The game never rests, which XCTest waits for before it touches an application. The home
    /// screen does, and a finger placed through it lands on whatever is in front.
    let screen = XCUIApplication(bundleIdentifier: "com.apple.springboard")
    let game = XCUIApplication(bundleIdentifier: "engine.forja.minimal")
    /// `scripts/play_ios.py` makes this file once it has seen the game under the finger.
    let seen = ProcessInfo.processInfo.environment["SEEN"]!
    /// The part of the screen under the stick that the line at the bottom of an iPhone takes.
    let bottomMargin = 34.0

    func testPlay() {
        say("ready")
        XCTAssert(game.wait(for: .runningForeground, timeout: 300), "the game did not start")
        // It takes a while to open its window, and misses a finger that lands before.
        for _ in 0..<60 where game.state != .notRunning && !FileManager.default.fileExists(atPath: seen) {
            pushRight()
        }
        XCTAssert(game.state != .notRunning, "the game ended before it was seen")
        say("left")
        XCUIDevice.shared.press(.home)
        Thread.sleep(forTimeInterval: 3)
        game.activate()
        say("returned")
        for _ in 0..<60 where game.state != .notRunning {
            pushRight()
        }
        say("finished")
    }

    /// The stick is 0.3 from the lower left corner. The first coin is two seconds to the right.
    private func pushRight() {
        let size = screen.frame.size
        let shorter = min(size.width, size.height)
        let corner = screen.coordinate(withNormalizedOffset: .zero)
        let (x, y) = (0.3 * shorter, size.height - bottomMargin - 0.3 * shorter)
        let middle = corner.withOffset(CGVector(dx: x, dy: y))
        let right = corner.withOffset(CGVector(dx: x + 0.5 * shorter, dy: y))
        middle.press(forDuration: 0, thenDragTo: right, withVelocity: .fast, thenHoldForDuration: 2)
    }

    private func say(_ step: String) {
        print("STEP \(step)")
        fflush(stdout)
    }
}
