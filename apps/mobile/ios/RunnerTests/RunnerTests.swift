import Testing

@testable import Runner

/// What the push relay carries. The server's plugin seals it the same way.
struct SealedTests {
  private let key = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8="
  private let data =
    "ZGVmZ2hpamtsbW5vMzmoREPYerxKGy+N+F9IkCexdWvsCdFehbDPK5TWyzy202KoOGbrd8fcV1yVI77hfiP5ilAmJAaZnsH5juXEqCSuuGa3JVVg503XYXK7E8pGCnBb0+e35P3dFLQUYDpztFPiT0lhmgzWirK8gDeamBMJrD21EM1Y11upk47bf6kSzOndCEAnCeVrNGrt+X64tIeaNDEo46gRwhYsjH2FjfURVDT5rMGJH2eBB3P6Kuy6077GQt027UJ1Yz2nrD2sq0thj4ovR3xiX0tDZRrSKGBotiKneCyd0jgi9MzFMctuB4LbgqULHjqMfPGIdaDxcPYni9Pkzevn0DpLAh7au/3NAQKNKBM8pi+WP6OQ7Z4="
  private let other = "HwECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8="

  @Test func opensWithTheRightKey() throws {
    let sealed = try #require(Sealed.open(data, with: ["someone else": other, "ada": key]))
    // The account is the one whose key it is, whatever the server wrote.
    #expect(sealed.type == "message")
    #expect(sealed.title == "Town Square")
    #expect(sealed.body == "@grace: Shall we ship it? 🎉")
    #expect(sealed.sound == true)
    #expect(sealed.badge == 3)
    #expect(
      sealed.about == [
        "account": "ada", "channel": "c1", "root": "", "post": "p1",
        "reply": "p1",
      ])
  }

  @Test func staysClosedWithAnother() {
    #expect(Sealed.open(data, with: ["someone else": other]) == nil)
  }
}
