package app.watchit.mobile

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ShakeDetectorTest {
  @Test
  fun triggersAfterTwoPeaksWithinWindowAndRespectsMinGapAndCooldown() {
    val detector = ShakeDetector {}
    assertFalse(detector.processSample(1000L, 1.5f))
    assertFalse(detector.processSample(1100L, 2.5f))
    assertFalse(detector.processSample(1150L, 2.6f))
    assertTrue(detector.processSample(1300L, 2.4f))
    assertFalse(detector.processSample(2000L, 2.9f))
    assertFalse(detector.processSample(2300L, 2.9f))
    assertFalse(detector.processSample(3400L, 2.5f))
    assertTrue(detector.processSample(3600L, 2.5f))
  }

  @Test
  fun redactsTokensAndUserPathsFromDiagnostics() {
    val raw = "Authorization: Bearer abc.def.ghi token=secret123 /Users/alex/watchit/data"
    val cleaned = DiagnosticsLog.redact(raw)
    assertFalse(cleaned.contains("abc.def.ghi"))
    assertFalse(cleaned.contains("secret123"))
    assertFalse(cleaned.contains("alex"))
    assertTrue(cleaned.contains("[REDACTED]"))
    assertTrue(cleaned.contains("[PATH]"))
  }
}
