package app.watchit.mobile

import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.Format
import androidx.media3.common.util.Consumer
import androidx.media3.common.util.UnstableApi
import androidx.media3.extractor.text.CuesWithTiming
import androidx.media3.extractor.text.DefaultSubtitleParserFactory
import androidx.media3.extractor.text.SubtitleParser

@OptIn(UnstableApi::class)
class OffsetSubtitleParserFactory(
  private val offsetMsProvider: () -> Long,
) : SubtitleParser.Factory {
  private val delegate = DefaultSubtitleParserFactory()

  override fun supportsFormat(format: Format): Boolean = delegate.supportsFormat(format)

  override fun getCueReplacementBehavior(format: Format): Int =
    delegate.getCueReplacementBehavior(format)

  override fun create(format: Format): SubtitleParser {
    val inner = delegate.create(format)
    return OffsetSubtitleParser(inner, offsetMsProvider)
  }
}

@OptIn(UnstableApi::class)
private class OffsetSubtitleParser(
  private val inner: SubtitleParser,
  private val offsetMsProvider: () -> Long,
) : SubtitleParser {
  override fun parse(
    data: ByteArray,
    offset: Int,
    length: Int,
    outputOptions: SubtitleParser.OutputOptions,
    output: Consumer<CuesWithTiming>,
  ) {
    val shiftUs = offsetMsProvider() * 1000L
    inner.parse(data, offset, length, outputOptions) { cues ->
      if (shiftUs == 0L || cues.startTimeUs == C.TIME_UNSET) {
        output.accept(cues)
      } else {
        val shiftedStart = (cues.startTimeUs + shiftUs).coerceAtLeast(0L)
        output.accept(CuesWithTiming(cues.cues, shiftedStart, cues.durationUs))
      }
    }
  }

  override fun getCueReplacementBehavior(): Int = inner.cueReplacementBehavior

  override fun reset() {
    inner.reset()
  }
}
