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
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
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

  private val mainHandler = Handler(Looper.getMainLooper())

  private var player: ExoPlayer? = null
  private var mediaSession: MediaSession? = null
  private var active = false
  private var lastError: String? = null
  private var videoWidth = 16
  private var videoHeight = 9
  private var currentUrl = ""
  private var currentTitle = ""
  private var currentSubtitle = ""
  private var currentArtworkUrl = ""
  private var currentSubtitleUrl = ""
  private var resizeMode = "fit"

  @Volatile
  private var subtitleOffsetMs = 0L

  @Volatile
  private var cachedSnapshot: String = emptySnapshotJson()

  @JvmStatic
  private external fun onStateChanged(stateJson: String)

  private val tickRunnable = object : Runnable {
    override fun run() {
      if (!active) return
      publishState()
      mainHandler.postDelayed(this, TICK_MS)
    }
  }

  private val listener = object : Player.Listener {
    override fun onPlaybackStateChanged(playbackState: Int) {
      updateKeepScreenOn()
      updatePipParams()
      publishState()
    }

    override fun onIsPlayingChanged(isPlaying: Boolean) {
      updateKeepScreenOn()
      updatePipParams()
      publishState()
    }

    override fun onTracksChanged(tracks: Tracks) {
      publishState()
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
      updateKeepScreenOn()
      publishState()
    }
  }

  @JvmStatic
  fun load(context: Context, payloadJson: String) {
    val appContext = context.applicationContext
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
      active = true

      recreatePlayer(appContext, headers)
      val exo = player ?: return@post
      val mediaItem = buildMediaItem(url, title, subtitle, artworkUrl, subtitleUrl)
      exo.setMediaItem(mediaItem, startPositionMs)
      exo.prepare()
      exo.playWhenReady = true

      MainActivity.current?.let { activity ->
        val view = activity.ensurePlayerView()
        view.player = exo
        activity.setResizeMode(resizeMode)
        activity.setVideoLayerActive(true)
      }

      updateKeepScreenOn()
      updatePipParams()
      startTicking()
      publishState()
    }
  }

  @JvmStatic
  fun play() {
    mainHandler.post {
      player?.play()
      updateKeepScreenOn()
      updatePipParams()
      publishState()
    }
  }

  @JvmStatic
  fun pause() {
    mainHandler.post {
      player?.pause()
      updateKeepScreenOn()
      updatePipParams()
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
  fun setSubtitle(trackId: String, externalUrl: String, offsetMs: Long) {
    mainHandler.post {
      val offsetChanged = subtitleOffsetMs != offsetMs
      subtitleOffsetMs = offsetMs
      val exo = player ?: return@post
      if (externalUrl.isNotBlank()) {
        currentSubtitleUrl = externalUrl
        reloadWithExternalSubtitle(exo, externalUrl)
        return@post
      }
      if (trackId == "off") {
        currentSubtitleUrl = ""
        val params = exo.trackSelectionParameters
          .buildUpon()
          .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true)
          .build()
        exo.trackSelectionParameters = params
        publishState()
        return@post
      }
      if (trackId.isNotBlank()) {
        selectTrack(exo, C.TRACK_TYPE_TEXT, trackId)
      }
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
      currentSubtitleUrl = ""
      stopTicking()
      player?.stop()
      player?.clearMediaItems()
      MainActivity.current?.setVideoLayerActive(false)
      updatePipParams()
      publishState()
    }
  }

  @JvmStatic
  fun enterPip() {
    mainHandler.post {
      val activity = MainActivity.current ?: return@post
      if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return@post
      activity.enterPictureInPictureMode(buildPipParams(activity))
    }
  }

  @JvmStatic
  fun stateJson(): String = cachedSnapshot

  fun isPlaying(): Boolean = active && (player?.isPlaying == true)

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
        publishState()
      }
    }
  }

  fun release() {
    mainHandler.post {
      active = false
      stopTicking()
      releasePlayerInternal()
      cachedSnapshot = emptySnapshotJson()
    }
  }

  private fun applySubtitleOffset(exo: ExoPlayer) {
    if (currentSubtitleUrl.isNotBlank()) {
      reloadWithExternalSubtitle(exo, currentSubtitleUrl)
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

  private fun recreatePlayer(context: Context, headers: Map<String, String>) {
    releasePlayerInternal()
    val httpFactory = DefaultHttpDataSource.Factory()
      .setAllowCrossProtocolRedirects(true)
    if (headers.isNotEmpty()) {
      httpFactory.setDefaultRequestProperties(headers)
    }
    val renderersFactory = DefaultRenderersFactory(context)
      .setExtensionRendererMode(DefaultRenderersFactory.EXTENSION_RENDERER_MODE_PREFER)
    val subtitleFactory = OffsetSubtitleParserFactory { subtitleOffsetMs }
    val mediaSourceFactory = DefaultMediaSourceFactory(httpFactory)
      .setSubtitleParserFactory(subtitleFactory)
    val audioAttributes = AudioAttributes.Builder()
      .setUsage(C.USAGE_MEDIA)
      .setContentType(C.AUDIO_CONTENT_TYPE_MOVIE)
      .build()
    val exo = ExoPlayer.Builder(context, renderersFactory)
      .setMediaSourceFactory(mediaSourceFactory)
      .setAudioAttributes(audioAttributes, true)
      .setHandleAudioBecomingNoisy(true)
      .build()
    exo.addListener(listener)
    player = exo
    mediaSession = MediaSession.Builder(context, exo).build()
  }

  private fun releasePlayerInternal() {
    mediaSession?.release()
    mediaSession = null
    player?.removeListener(listener)
    player?.release()
    player = null
  }

  private fun reloadWithExternalSubtitle(exo: ExoPlayer, subtitleUrl: String) {
    if (currentUrl.isBlank()) return
    val position = exo.currentPosition.coerceAtLeast(0L)
    val shouldPlay = exo.playWhenReady
    val speed = exo.playbackParameters.speed
    val mediaItem = buildMediaItem(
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
    exo.setMediaItem(mediaItem, position)
    exo.setPlaybackSpeed(speed)
    exo.prepare()
    exo.playWhenReady = shouldPlay
    publishState()
  }

  private fun buildMediaItem(
    url: String,
    title: String,
    subtitle: String,
    artworkUrl: String,
    subtitleUrl: String,
  ): MediaItem {
    val metaBuilder = MediaMetadata.Builder().setTitle(title)
    if (subtitle.isNotBlank()) {
      metaBuilder.setSubtitle(subtitle)
      metaBuilder.setArtist(subtitle)
    }
    if (artworkUrl.isNotBlank()) {
      metaBuilder.setArtworkUri(Uri.parse(artworkUrl))
    }
    val builder = MediaItem.Builder()
      .setUri(Uri.parse(url))
      .setMediaMetadata(metaBuilder.build())
    if (subtitleUrl.isNotBlank()) {
      val sub = MediaItem.SubtitleConfiguration.Builder(Uri.parse(subtitleUrl))
        .setMimeType(subtitleMimeType(subtitleUrl))
        .setSelectionFlags(C.SELECTION_FLAG_DEFAULT)
        .build()
      builder.setSubtitleConfigurations(listOf(sub))
    }
    return builder.build()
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

  private fun startTicking() {
    mainHandler.removeCallbacks(tickRunnable)
    mainHandler.postDelayed(tickRunnable, TICK_MS)
  }

  private fun stopTicking() {
    mainHandler.removeCallbacks(tickRunnable)
  }

  private fun publishState() {
    val json = buildSnapshotJson()
    cachedSnapshot = json
    try {
      onStateChanged(json)
    } catch (_: UnsatisfiedLinkError) {
    }
  }

  private fun buildSnapshotJson(): String {
    val exo = player
    if (!active || exo == null) {
      return emptySnapshotJson()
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
    root.put("audio_tracks", collectTracks(exo.currentTracks, C.TRACK_TYPE_AUDIO))
    root.put("subtitle_tracks", collectTracks(exo.currentTracks, C.TRACK_TYPE_TEXT))
    return root.toString()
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

  private fun emptySnapshotJson(): String {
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
    root.put("audio_tracks", JSONArray())
    root.put("subtitle_tracks", JSONArray())
    return root.toString()
  }
}
