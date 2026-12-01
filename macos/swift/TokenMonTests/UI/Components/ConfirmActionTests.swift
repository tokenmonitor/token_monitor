@testable import TokenMon
import XCTest

final class ConfirmActionTests: XCTestCase {
    /// Every client words the quit and sign-out confirmation the same way.
    func testConfirmQuestionWording() {
        XCTAssertEqual(ConfirmAction.question("quit TokenMon"), "Are you sure you want to quit TokenMon?")
        XCTAssertEqual(
            ConfirmAction.question("sign out of Claude"),
            "Are you sure you want to sign out of Claude?"
        )
    }
}
