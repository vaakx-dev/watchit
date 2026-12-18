package app.watchit.mobile

import android.app.PendingIntent
import android.app.PictureInPictureParams
import android.app.RemoteAction
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Rational
import androidx.annotation.OptIn
import androidx.annotation.RequiresApi
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.common.VideoSize
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.exoplayer.source.MediaSource
import androidx.media3.exoplayer.source.MergingMediaSource
import androidx.media3.exoplayer.source.SingleSampleMediaSource
import androidx.media3.session.MediaSession
import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale

@OptIn(UnstableApi::class)
object NativePlayerController {
  const val ACTION_PIP_SEEK_BACK = "app.watchit.mobile.pip.SEEK_BACK"
  const val ACTION_PIP_TOGGLE_PLAY = "app.watchit.mobile.pip.TOGGLE_PLAY"
  const val ACTION_PIP_SEEK_FORWARD = "app.watchit.mobile.pip.SEEK_FORWARD"

  private const val TICK_MS = 250L
  private const val MIN_PIP_RATIO = 0.42f
  private const val MAX_PIP_RATIO = 2.38f
  private const val CONNECT_TIMEOUT_MS = 8_000
  private const val READ_TIMEOUT_MS = 15_000
  private const val MIN_BUFFER_MS = 15_000
  private const val MAX_BUFFER_MS = 50_000
  private const val START_BUFFER_MS = 1_000
  private const val REBUFFER_MS = 2_000
  private const val EMPTY_TRACKS_JSON = "\"audio_tracks\":[],\"subtitle_tracks\":[]"

  private data class CachedSnapshot(val baseJson: String, val tracksJson: String)

  private val mainHandler = Handler(Looper.getMainLooper())

  private var appContextRef: Context? = null
  private var player: ExoPlayer? = null
  private var mediaSession: MediaSession? = null
  private var httpFactory: DefaultHttpDataSource.Factory? = null
  private var mediaSourceFactory: DefaultMediaSourceFactory? = null
  private var currentHeaders: Map<String, String> = emptyMap()
  private var active = false
  private var lastError: String? = null
  private var lastErrorWasNetwork = false
  private var retriedAfterNetworkError = false
  private var videoWidth = 16
  private var videoHeight = 9
  private var currentUrl = ""
  private var currentTitle = ""
  private var currentSubtitle = ""
  private var currentArtworkUrl = ""
  private var currentSubtitleUrl = ""
  private var resizeMode = "fit"
  private var volumeLevel = 1.0f
  private var muted = false
  private var cachedTracksJson = EMPTY_TRACKS_JSON

  @Volatile
  private var subtitleOffsetMs = 0L

  @Volatile
  private var latestSnapshot = CachedSnapshot(emptyBaseSnapshotJson(), EMPTY_TRACKS_JSON)

  @JvmStatic
  private external fun onStateChanged(stateJson: String)

  private val tickRunnable = object : Runnable {
    override fun run() {
      val exo = player
      if (!active || exo == null || (!exo.isPlaying && exo.playbackState != Player.STATE_BUFFERING)) {
        return
      }
      publishState()
      mainHandler.postDelayed(this, TICK_MS)
    }
  }

  private val listener = object : Player.Listener {
    override fun onPlaybackStateChanged(playbackState: Int) {
      updateKeepScreenOn()
      updatePipParams()
      syncTicking()
      publishState()
    }

    override fun onIsPlayingChanged(isPlaying: Boolean) {
      if (isPlaying) {
        lastError = null
        lastErrorWasNetwork = false
        retriedAfterNetworkError = false
      }
      if (active) {
        appContextRef?.let { WatchitPlaybackService.start(it, currentTitle, currentSubtitle, isPlaying) }
      }
      updateKeepScreenOn()
      updatePipParams()
      syncTicking()
      publishState()
    }

    override fun onTracksChanged(tracks: Tracks) {
      cachedTracksJson = buildTracksJson(tracks)
      publishState(includeTracks = true)
    }

    override fun onPlaybackParametersChanged(playbackParameters: PlaybackParameters) {
      publishState()
    }

    override fun onVideoSizeChanged(videoSize: VideoSize) {
      if (videoSize.width > 0 && videoSize.height > 0) {
        videoWidth = videoSize.width
        videoHeight = videoSize.height
        updatePipParams()
      }
    }

    override fun onPlayerError(error: PlaybackException) {
      lastError = error.localizedMessage ?: error.errorCodeName
      lastErrorWasNetwork = isNetworkError(error.errorCode)
      updateKeepScreenOn()
      stopTicking()
      publishState()
    }
  }

  @JvmStatic
  fun load(context: Context, payloadJson: String) {
    val appContext = context.applicationContext
    appContextRef = appContext
    mainHandler.post {
      val payload = JSONObject(payloadJson)
      val url = payload.getString("url")
      val title = payload.optString("title", "")
      val subtitle = payload.optString("subtitle", "")
      val artworkUrl = payload.optString("artwork_url", "")
      val subtitleUrl = payload.optString("subtitle_url", "")
      val startPositionMs = payload.optLong("start_position_ms", 0L).coerceAtLeast(0L)
      val headers = parseHeaders(payload.optJSONObject("headers"))

      currentUrl = url
      currentTitle = title
      currentSubtitle = subtitle
      currentArtworkUrl = artworkUrl
      currentSubtitleUrl = subtitleUrl
      subtitleOffsetMs = 0L
      lastError = null
      lastErrorWasNetwork = false
      retriedAfterNetworkError = false
      cachedTracksJson = EMPTY_TRACKS_JSON
      active = true

      ensurePlayer(appContext, headers)
      val exo = player ?: return@post
      applyAudioOutput(exo)
      exo.setPlaybackSpeed(1.0f)
      exo.trackSelectionParameters = exo.trackSelectionParameters
        .buildUpon()
        .clearOverrides()
        .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, false)
        .build()
      val source = buildMediaSource(url, title, subtitle, artworkUrl, subtitleUrl)
      exo.setMediaSource(source, startPositionMs)
      exo.prepare()
      exo.playWhenReady = true

      MainActivity.current?.let { activity ->
        val view = activity.ensurePlayerView()
        view.player = exo
        activity.setResizeMode(resizeMode)
        activity.setVideoLayerActive(true)
      }

      WatchitPlaybackService.start(appContext, title, subtitle)
      updateKeepScreenOn()
      updatePipParams()
      syncTicking()
      publishState(includeTracks = true)
    }
  }

  @JvmStatic
  fun play() {
    mainHandler.post {
      player?.play()
      updateKeepScreenOn()
      updatePipParams()
      syncTicking()
      publishState()
    }
  }

  @JvmStatic
  fun pause() {
    mainHandler.post {
      player?.pause()
      updateKeepScreenOn()
      updatePipParams()
      syncTicking()
      publishState()
    }
  }

  @JvmStatic
  fun seek(positionMs: Long) {
    mainHandler.post {
      player?.seekTo(positionMs.coerceAtLeast(0L))
      publishState()
    }
  }

  @JvmStatic
  fun setSpeed(speed: Float) {
    mainHandler.post {
      val clamped = speed.coerceIn(0.25f, 4.0f)
      player?.setPlaybackSpeed(clamped)
      publishState()
    }
  }

  @JvmStatic
  fun setVolume(level: Float) {
    mainHandler.post {
      volumeLevel = level.coerceIn(0f, 1f)
      if (volumeLevel > 0f && muted) {
        muted = false
      }
      player?.let { applyAudioOutput(it) }
    }
  }

  @JvmStatic
  fun setMuted(isMuted: Boolean) {
    mainHandler.post {
      muted = isMuted
      player?.let { applyAudioOutput(it) }
    }
  }

  @JvmStatic
  fun setResizeMode(mode: String) {
    mainHandler.post {
      resizeMode = when (mode) {
        "zoom", "fill" -> mode
        else -> "fit"
      }
      MainActivity.current?.setResizeMode(resizeMode)
      publishState()
    }
  }

  @JvmStatic
  fun setSubtitleStyle(fontScale: Float, bgOpacity: Float, bottomPaddingFraction: Float) {
    mainHandler.post {
      MainActivity.current?.setSubtitleStyle(fontScale, bgOpacity, bottomPaddingFraction)
    }
  }

  @JvmStatic
  fun setControlsVisible(visible: Boolean) {
    mainHandler.post {
      MainActivity.current?.setControlsVisible(visible)
    }
  }

  @JvmStatic
  fun setSubtitle(trackId: String, externalUrl: String, offsetMs: Long) {
    mainHandler.post {
      val offsetChanged = subtitleOffsetMs != offsetMs
      subtitleOffsetMs = offsetMs
      val exo = player ?: return@post
      if (externalUrl.isNotBlank()) {
        currentSubtitleUrl = externalUrl
        applyMergedSubtitle(exo, externalUrl)
        return@post
      }
      if (trackId.isBlank() || trackId == "off") {
        currentSubtitleUrl = ""
        val params = exo.trackSelectionParameters
          .buildUpon()
          .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true)
          .build()
        exo.trackSelectionParameters = params
        publishState()
        return@post
      }
      selectTrack(exo, C.TRACK_TYPE_TEXT, trackId)
      if (offsetChanged) {
        applySubtitleOffset(exo)
      }
      publishState()
    }
  }

  @JvmStatic
  fun setAudio(trackId: String) {
    mainHandler.post {
      val exo = player ?: return@post
      selectTrack(exo, C.TRACK_TYPE_AUDIO, trackId)
      publishState()
    }
  }

  @JvmStatic
  fun stop() {
    mainHandler.post {
      active = false
      lastError = null
      lastErrorWasNetwork = false
      retriedAfterNetworkError = false
      currentSubtitleUrl = ""
      cachedTracksJson = EMPTY_TRACKS_JSON
      stopTicking()
      player?.stop()
      player?.clearMediaItems()
      appContextRef?.let { WatchitPlaybackService.stop(it) }
      MainActivity.current?.setVideoLayerActive(false)
      updatePipParams()
      publishState(includeTracks = true)
    }
  }

  @JvmStatic
  fun enterPip() {
    mainHandler.post {
      val activity = MainActivity.current ?: return@post
      enterPipSync(activity)
    }
  }

  fun enterPipSync(activity: MainActivity) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
    if (!isPlaying()) return
    try {
      activity.enterPictureInPictureMode(buildPipParams(activity))
    } catch (_: IllegalStateException) {
    }
  }

  @JvmStatic
  fun stateJson(): String {
    val snapshot = latestSnapshot
    return mergeSnapshotJson(snapshot.baseJson, snapshot.tracksJson)
  }

  fun currentMediaSession(): MediaSession? = mediaSession

  fun isPlaying(): Boolean = active && (player?.isPlaying == true)

  fun onNetworkRestored() {
    mainHandler.post {
      val exo = player ?: return@post
      if (!active || !lastErrorWasNetwork || retriedAfterNetworkError) return@post
      retriedAfterNetworkError = true
      lastError = null
      lastErrorWasNetwork = false
      val position = exo.currentPosition.coerceAtLeast(0L)
      exo.prepare()
      exo.seekTo(position)
      exo.playWhenReady = true
      syncTicking()
      publishState()
    }
  }

  fun togglePlayPause() {
    mainHandler.post {
      val exo = player ?: return@post
      if (exo.isPlaying) {
        exo.pause()
      } else {
        exo.play()
      }
      updateKeepScreenOn()
      updatePipParams()
      syncTicking()
      publishState()
    }
  }

  fun seekRelative(deltaMs: Long) {
    mainHandler.post {
      val exo = player ?: return@post
      val duration = if (exo.duration == C.TIME_UNSET) Long.MAX_VALUE else exo.duration
      val target = (exo.currentPosition + deltaMs).coerceIn(0L, duration)
      exo.seekTo(target)
      publishState()
    }
  }

  fun onActivityPause() {
    mainHandler.post {
      if (active) {
        player?.pause()
        updateKeepScreenOn()
        stopTicking()
        publishState()
      }
    }
  }

  fun release() {
    mainHandler.post {
      active = false
      stopTicking()
      appContextRef?.let { WatchitPlaybackService.stop(it) }
      releasePlayerInternal()
      cachedTracksJson = EMPTY_TRACKS_JSON
      latestSnapshot = CachedSnapshot(emptyBaseSnapshotJson(), EMPTY_TRACKS_JSON)
    }
  }

  private fun applyAudioOutput(exo: ExoPlayer) {
    exo.volume = if (muted) 0f else volumeLevel
  }

  private fun isNetworkError(code: Int): Boolean =
    code in PlaybackException.ERROR_CODE_IO_UNSPECIFIED..PlaybackException.ERROR_CODE_IO_READ_POSITION_OUT_OF_RANGE

  private fun applySubtitleOffset(exo: ExoPlayer) {
    if (currentSubtitleUrl.isNotBlank()) {
      applyMergedSubtitle(exo, currentSubtitleUrl)
      return
    }
    exo.seekTo(exo.currentPosition.coerceAtLeast(0L))
  }

  private fun updateKeepScreenOn() {
    val exo = player
    val keepOn = active && exo != null && (exo.isPlaying || exo.playbackState == Player.STATE_BUFFERING)
    MainActivity.current?.setKeepScreenOn(keepOn)
  }

  private fun updatePipParams() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
    val activity = MainActivity.current ?: return
    try {
      activity.setPictureInPictureParams(buildPipParams(activity))
    } catch (_: IllegalStateException) {
    }
  }

  @RequiresApi(Build.VERSION_CODES.O)
  private fun buildPipParams(activity: MainActivity): PictureInPictureParams {
    val ratio = clampedAspectRatio(videoWidth, videoHeight)
    val builder = PictureInPictureParams.Builder()
      .setAspectRatio(ratio)
      .setActions(buildPipActions(activity))
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      builder.setAutoEnterEnabled(isPlaying())
      builder.setSeamlessResizeEnabled(true)
    }
    return builder.build()
  }

  @RequiresApi(Build.VERSION_CODES.O)
  private fun buildPipActions(context: Context): List<RemoteAction> {
    val playing = isPlaying()
    val playIcon = if (playing) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play
    val playTitle = if (playing) "Pause" else "Play"
    return listOf(
      pipAction(context, 101, ACTION_PIP_SEEK_BACK, android.R.drawable.ic_media_rew, "Back 10s"),
      pipAction(context, 102, ACTION_PIP_TOGGLE_PLAY, playIcon, playTitle),
      pipAction(context, 103, ACTION_PIP_SEEK_FORWARD, android.R.drawable.ic_media_ff, "Forward 10s")
    )
  }

  @RequiresApi(Build.VERSION_CODES.O)
  private fun pipAction(
    context: Context,
    requestCode: Int,
    action: String,
    iconRes: Int,
    label: String,
  ): RemoteAction {
    val intent = Intent(action).setPackage(context.packageName)
    val pending = PendingIntent.getBroadcast(
      context,
      requestCode,
      intent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )
    return RemoteAction(Icon.createWithResource(context, iconRes), label, label, pending)
  }

  private fun ensurePlayer(context: Context, headers: Map<String, String>) {
    if (player != null && currentHeaders == headers) {
      return
    }
    releasePlayerInternal()
    val factory = DefaultHttpDataSource.Factory()
      .setAllowCrossProtocolRedirects(true)
      .setConnectTimeoutMs(CONNECT_TIMEOUT_MS)
      .setReadTimeoutMs(READ_TIMEOUT_MS)
    if (headers.isNotEmpty()) {
      factory.setDefaultRequestProperties(headers)
    }
    val renderersFactory = DefaultRenderersFactory(context)
      .setExtensionRendererMode(DefaultRenderersFactory.EXTENSION_RENDERER_MODE_ON)
    val loadControl = DefaultLoadControl.Builder()
      .setBufferDurationsMs(MIN_BUFFER_MS, MAX_BUFFER_MS, START_BUFFER_MS, REBUFFER_MS)
      .build()
    val subtitleFactory = OffsetSubtitleParserFactory { subtitleOffsetMs }
    val sourceFactory = DefaultMediaSourceFactory(factory)
      .setSubtitleParserFactory(subtitleFactory)
    val audioAttributes = AudioAttributes.Builder()
      .setUsage(C.USAGE_MEDIA)
      .setContentType(C.AUDIO_CONTENT_TYPE_MOVIE)
      .build()
    val exo = ExoPlayer.Builder(context, renderersFactory)
      .setLoadControl(loadControl)
      .setMediaSourceFactory(sourceFactory)
      .setAudioAttributes(audioAttributes, true)
      .setHandleAudioBecomingNoisy(true)
      .build()
    exo.addListener(listener)
    httpFactory = factory
    mediaSourceFactory = sourceFactory
    currentHeaders = headers
    player = exo
    mediaSession = MediaSession.Builder(context, exo).build()
  }

  private fun releasePlayerInternal() {
    mediaSession?.release()
    mediaSession = null
    player?.removeListener(listener)
    player?.release()
    player = null
    httpFactory = null
    mediaSourceFactory = null
    currentHeaders = emptyMap()
  }

  private fun applyMergedSubtitle(exo: ExoPlayer, subtitleUrl: String) {
    if (currentUrl.isBlank()) return
    val position = exo.currentPosition.coerceAtLeast(0L)
    val shouldPlay = exo.playWhenReady
    val speed = exo.playbackParameters.speed
    val source = buildMediaSource(
      currentUrl,
      currentTitle,
      currentSubtitle,
      currentArtworkUrl,
      subtitleUrl
    )
    exo.trackSelectionParameters = exo.trackSelectionParameters
      .buildUpon()
      .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, false)
      .build()
    exo.setMediaSource(source, position)
    exo.setPlaybackSpeed(speed)
    exo.prepare()
    exo.playWhenReady = shouldPlay
    publishState()
  }

  private fun buildMediaSource(
    url: String,
    title: String,
    subtitle: String,
    artworkUrl: String,
    subtitleUrl: String,
  ): MediaSource {
    val sourceFactory = requireNotNull(mediaSourceFactory)
    val baseItem = buildBaseMediaItem(url, title, subtitle, artworkUrl)
    val videoSource = sourceFactory.createMediaSource(baseItem)
    if (subtitleUrl.isBlank()) {
      return videoSource
    }
    val subConfig = MediaItem.SubtitleConfiguration.Builder(Uri.parse(subtitleUrl))
      .setMimeType(subtitleMimeType(subtitleUrl))
      .setSelectionFlags(C.SELECTION_FLAG_DEFAULT)
      .build()
    val dataFactory = requireNotNull(httpFactory)
    val subSource = SingleSampleMediaSource.Factory(dataFactory)
      .createMediaSource(subConfig, C.TIME_UNSET)
    return MergingMediaSource(videoSource, subSource)
  }

  private fun buildBaseMediaItem(
    url: String,
    title: String,
    subtitle: String,
    artworkUrl: String,
  ): MediaItem {
    val metaBuilder = MediaMetadata.Builder().setTitle(title)
    if (subtitle.isNotBlank()) {
      metaBuilder.setSubtitle(subtitle)
      metaBuilder.setArtist(subtitle)
    }
    if (artworkUrl.isNotBlank()) {
      metaBuilder.setArtworkUri(Uri.parse(artworkUrl))
    }
    return MediaItem.Builder()
      .setUri(Uri.parse(url))
      .setMediaMetadata(metaBuilder.build())
      .build()
  }

  private fun subtitleMimeType(url: String): String {
    val clean = url.substringBefore('?').lowercase(Locale.ROOT)
    return when {
      clean.endsWith(".srt") -> MimeTypes.APPLICATION_SUBRIP
      clean.endsWith(".ass") || clean.endsWith(".ssa") -> MimeTypes.TEXT_SSA
      clean.endsWith(".ttml") || clean.endsWith(".xml") -> MimeTypes.APPLICATION_TTML
      else -> MimeTypes.TEXT_VTT
    }
  }

  private fun selectTrack(exo: ExoPlayer, trackType: Int, trackId: String) {
    val parsed = parseTrackId(trackId) ?: return
    val groups = exo.currentTracks.groups
    if (parsed.first !in groups.indices) return
    val group = groups[parsed.first]
    if (group.type != trackType || parsed.second !in 0 until group.length) return
    val params = exo.trackSelectionParameters
      .buildUpon()
      .setTrackTypeDisabled(trackType, false)
      .clearOverridesOfType(trackType)
      .addOverride(TrackSelectionOverride(group.mediaTrackGroup, parsed.second))
      .build()
    exo.trackSelectionParameters = params
  }

  private fun parseTrackId(trackId: String): Pair<Int, Int>? {
    val parts = trackId.split(":")
    if (parts.size != 2) return null
    val groupIndex = parts[0].removePrefix("g").toIntOrNull() ?: return null
    val trackIndex = parts[1].removePrefix("t").toIntOrNull() ?: return null
    return Pair(groupIndex, trackIndex)
  }

  private fun parseHeaders(obj: JSONObject?): Map<String, String> {
    if (obj == null) return emptyMap()
    val result = LinkedHashMap<String, String>()
    val keys = obj.keys()
    while (keys.hasNext()) {
      val key = keys.next()
      result[key] = obj.optString(key, "")
    }
    return result
  }

  private fun syncTicking() {
    val exo = player
    val shouldTick = active && exo != null && (exo.isPlaying || exo.playbackState == Player.STATE_BUFFERING)
    if (shouldTick) {
      mainHandler.removeCallbacks(tickRunnable)
      mainHandler.postDelayed(tickRunnable, TICK_MS)
    } else {
      stopTicking()
    }
  }

  private fun stopTicking() {
    mainHandler.removeCallbacks(tickRunnable)
  }

  private fun publishState(includeTracks: Boolean = false) {
    val baseJson = buildBaseSnapshotJson()
    latestSnapshot = CachedSnapshot(baseJson, cachedTracksJson)
    val payload = if (includeTracks) mergeSnapshotJson(baseJson, cachedTracksJson) else baseJson
    try {
      onStateChanged(payload)
    } catch (_: UnsatisfiedLinkError) {
    }
  }

  private fun buildBaseSnapshotJson(): String {
    val exo = player
    if (!active || exo == null) {
      return emptyBaseSnapshotJson()
    }
    val duration = if (exo.duration == C.TIME_UNSET) 0L else exo.duration.coerceAtLeast(0L)
    val root = JSONObject()
    root.put("active", true)
    root.put("playing", exo.isPlaying)
    root.put("buffering", exo.playbackState == Player.STATE_BUFFERING)
    root.put("ended", exo.playbackState == Player.STATE_ENDED)
    root.put("position_ms", exo.currentPosition.coerceAtLeast(0L))
    root.put("duration_ms", duration)
    root.put("buffered_ms", exo.bufferedPosition.coerceAtLeast(0L))
    root.put("speed", exo.playbackParameters.speed.toDouble())
    root.put("subtitle_offset_ms", subtitleOffsetMs)
    root.put("resize_mode", resizeMode)
    root.put("error", lastError ?: JSONObject.NULL)
    return root.toString()
  }

  private fun buildTracksJson(tracks: Tracks): String {
    val audio = collectTracks(tracks, C.TRACK_TYPE_AUDIO).toString()
    val subtitle = collectTracks(tracks, C.TRACK_TYPE_TEXT).toString()
    return "\"audio_tracks\":$audio,\"subtitle_tracks\":$subtitle"
  }

  private fun mergeSnapshotJson(baseJson: String, tracksJson: String): String {
    return baseJson.dropLast(1) + "," + tracksJson + "}"
  }

  private fun collectTracks(tracks: Tracks, trackType: Int): JSONArray {
    val result = JSONArray()
    val groups = tracks.groups
    for (groupIndex in groups.indices) {
      val group = groups[groupIndex]
      if (group.type != trackType) continue
      for (trackIndex in 0 until group.length) {
        if (!group.isTrackSupported(trackIndex)) continue
        val format = group.getTrackFormat(trackIndex)
        val item = JSONObject()
        item.put("id", "g$groupIndex:t$trackIndex")
        item.put("label", trackLabel(format, result.length()))
        item.put("language", format.language ?: JSONObject.NULL)
        item.put("codec", format.sampleMimeType ?: format.codecs ?: JSONObject.NULL)
        if (trackType == C.TRACK_TYPE_AUDIO) {
          item.put("channels", if (format.channelCount > 0) format.channelCount else JSONObject.NULL)
        }
        item.put("selected", group.isTrackSelected(trackIndex))
        result.put(item)
      }
    }
    return result
  }

  private fun trackLabel(format: androidx.media3.common.Format, index: Int): String {
    val label = format.label
    if (!label.isNullOrBlank()) return label
    val language = format.language
    if (!language.isNullOrBlank()) {
      val display = Locale.forLanguageTag(language).displayLanguage
      if (display.isNotBlank()) return display
      return language
    }
    return "Track ${index + 1}"
  }

  private fun clampedAspectRatio(width: Int, height: Int): Rational {
    val safeW = width.coerceAtLeast(1)
    val safeH = height.coerceAtLeast(1)
    val ratio = safeW.toFloat() / safeH.toFloat()
    val clamped = ratio.coerceIn(MIN_PIP_RATIO, MAX_PIP_RATIO)
    return Rational((clamped * 1000).toInt(), 1000)
  }

  private fun emptyBaseSnapshotJson(): String {
    val root = JSONObject()
    root.put("active", false)
    root.put("playing", false)
    root.put("buffering", false)
    root.put("ended", false)
    root.put("position_ms", 0L)
    root.put("duration_ms", 0L)
    root.put("buffered_ms", 0L)
    root.put("speed", 1.0)
    root.put("subtitle_offset_ms", 0L)
    root.put("resize_mode", resizeMode)
    root.put("error", lastError ?: JSONObject.NULL)
    return root.toString()
  }
}
